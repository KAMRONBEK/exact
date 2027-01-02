//! One component's declarations, action bodies and view, checked in the
//! order their types need: initializers, derives to a fixpoint, resources,
//! handler call sites, settled writes and derives, action bodies, then the view.

use super::{
    checks::{self, check_view, infer_owned_state_initializers},
    err, infer, record_source, ComponentTypes, Ref, Scope, Shapes, Sink, Ty, TypeError, Types,
};
mod captures;
mod derives;
use captures::{
    reads_state, refine_framed_tasks, revisit_initializers, share_captures, state_scope,
    untyped_capture,
};

use crate::calls::{Handlers, CAPTURE};
use crate::visits::{Repeats, Visits};
pub(super) use contract_syntax::first_free;
use contract_syntax::inline::calls::shown;
use contract_syntax::{Binding, Component, Expanded, Expr, Node, Nodes, Owner, Param, Span};
use std::{collections::BTreeMap, sync::Arc};

/// What expansion adds to the root's declarations and view for typechecking.
#[derive(Default)]
pub(crate) struct Expansion<'a> {
    pub(crate) repeats: Repeats,
    pub(crate) owners: Option<&'a [Owner]>,
    file: Option<&'a contract_syntax::File>,
    expanded: Option<&'a Expanded>,
    pub(crate) component_params: Vec<Option<&'a [Ty]>>,
}

impl<'a> Expansion<'a> {
    pub(crate) fn checked(
        expanded: &'a Expanded,
        file: &'a contract_syntax::File,
        types: &'a Types,
    ) -> Self {
        // Only a parameter its author left unannotated can be typed one way
        // by its component and another by the root.
        let inferred =
            |c: &Component| (c.actions.iter().flat_map(|a| &a.params)).any(|p| p.ty.is_none());
        let component_params = if file.components.iter().skip(1).any(inferred) {
            let mut params = std::collections::HashMap::new();
            for (c, ct) in file.components.iter().zip(&types.components).skip(1) {
                for (action, action_params) in c.actions.iter().zip(&ct.actions) {
                    params
                        .entry((c.name.as_str(), action.name.as_str()))
                        .or_insert(action_params.as_slice());
                }
            }
            expanded
                .component_actions()
                .map(|(instance, name)| {
                    params
                        .get(&(instance.component.as_str(), shown(name)))
                        .copied()
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            repeats: Node::repeated_lists(
                &expanded.root.view,
                expanded.repeats || expanded.settled_layouts,
            ),
            owners: Some(&expanded.owners),
            file: Some(file),
            expanded: Some(expanded),
            component_params,
        }
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static SCOPE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;

/// Check one component, recording each refusal in `sink` and carrying on
/// with `?` wherever a type could not be found, so one run reports every
/// independent mistake (a consequence of an earlier one mentions `?`, and
/// the sink drops it).
pub(crate) fn check_component(
    c: &Component,
    types: &Types,
    owners: Option<&[Owner]>,
    sink: &mut Sink,
) -> ComponentTypes {
    let expansion = Expansion {
        owners,
        ..Expansion::default()
    };
    check_component_expanded(c, types, &expansion, &[], sink)
}

/// [`check_component`], an untyped action parameter taking the type
/// `inferred` gives it (by action, then parameter) where it has one: what the
/// expanded root's uses inferred, when the root is checked again as written.
pub(crate) fn check_component_with(
    c: &Component,
    types: &Types,
    owners: Option<&[Owner]>,
    inferred: &[Vec<Ty>],
    sink: &mut Sink,
) -> ComponentTypes {
    let expansion = Expansion {
        owners,
        ..Expansion::default()
    };
    check_component_expanded(c, types, &expansion, inferred, sink)
}

pub(super) fn declaration_count(c: &Component) -> usize {
    c.props.len()
        + c.injects.len()
        + c.states.len()
        + c.derives.len()
        + c.resources.len()
        + c.mutations.len()
        + c.actions.len()
}

pub(crate) fn check_component_expanded(
    c: &Component,
    types: &Types,
    expansion: &Expansion<'_>,
    inferred: &[Vec<Ty>],
    sink: &mut Sink,
) -> ComponentTypes {
    let owners = expansion.owners;
    let shapes = &types.shapes;
    let mut ct = ComponentTypes {
        name: c.name.clone(),
        ..ComponentTypes::default()
    };
    // Duplicate names across all declarations.
    let mut seen = std::collections::HashMap::with_capacity(declaration_count(c));
    for (name, span) in c
        .props
        .iter()
        .map(|p| (p.name.as_str(), p.span))
        .chain(c.injects.iter().map(|p| (p.name.as_str(), p.span)))
        .chain(c.states.iter().map(|s| (s.name.as_str(), s.span)))
        .chain(c.derives.iter().map(|d| (d.name.as_str(), d.span)))
        .chain(c.resources.iter().map(|r| (r.name.as_str(), r.span)))
        .chain(c.mutations.iter().map(|m| (m.name.as_str(), m.span)))
        .chain(c.actions.iter().map(|a| (a.name.as_str(), a.span)))
    {
        if let Some(first) = seen.insert(name, span) {
            // `mutation exported` and `action exported`: say that the
            // kinds share one set of names.
            sink.push(TypeError::new("type-duplicate-name", format!(
                    "`{name}` is declared twice in `{}` (first on line {}): its props, injects, states, derives, resources, mutations and actions share one set of names; rename one",
                    c.name, first.line
                ), span));
        }
    }
    ct.props.reserve(c.props.len() + c.injects.len());
    for p in &c.props {
        let ty = match &p.ty {
            Some(t) => sink.keep(shapes.resolve(t)),
            None => sink.keep(err(
                "type-prop-untyped",
                format!("prop `{}` needs a type", p.name),
                p.span,
            )),
        };
        if let Some(e) = hides_fn(c, p, &ty, "prop", shapes) {
            sink.push(e);
        }
        ct.props.push(ty);
    }
    crate::uses::check_binding_pair(c, &ct, sink);
    for p in &c.injects {
        let ty = match &p.ty {
            Some(t) => sink.keep(shapes.resolve(t)),
            None => sink.keep(err(
                "type-inject-untyped",
                format!("inject `{}` needs a type", p.name),
                p.span,
            )),
        };
        if let Some(e) = hides_fn(c, p, &ty, "inject", shapes) {
            sink.push(e);
        }
        ct.props.push(ty);
    }
    ct.resources.reserve(c.resources.len());
    for r in &c.resources {
        let t = sink.keep(shapes.resolve_value_with(&r.shape, || format!("resource `{}`", r.name)));
        let visible = crate::each::visible(r, t);
        if let Some(pages) = &r.pages {
            sink.keep_unit(shapes.bounded(&visible, pages.span));
        }
        ct.resources.push(visible);
    }
    ct.mutations.reserve(c.mutations.len());
    for m in &c.mutations {
        let t = sink.keep(shapes.resolve_value_with(&m.shape, || format!("mutation `{}`", m.name)));
        // A mutation holds `option<T>` of its answer (LLP 1090 D2).
        sink.keep_unit(shapes.bounded(&Ty::Option(Box::new(t.clone())), m.shape.span()));
        ct.mutations.push(t);
        super::mutations::check(c, m, owners.is_none(), sink);
    }
    // Slots from initializers (may hold `?` inside an option).
    if !c.states.is_empty() {
        let mut scope = state_scope(c, &ct);
        for (i, s) in c.states.iter().enumerate() {
            let t = if i == 0 && owners.is_some() && shapes.routes.is_some() {
                Ty::Record("Router".into())
            } else if owners
                .and_then(|owners| owners.get(i))
                .is_some_and(|o| *o != Owner::Root)
            {
                // A child's state, typed in its use site's scope once the
                // derives and resources it may read are
                // (`infer_owned_state_initializers`).
                Ty::Unknown
            } else if let Some((name, span)) = expansion
                .file
                .and_then(|file| crate::calls::split_read(file, shapes, &s.expr))
            {
                sink.push(TypeError::new(
                    "type-initializer-scope",
                    format!("Root state initializers run before `{name}` is available. Read it in the view or in a `derive` that no route guard uses."),
                    span,
                ));
                // Keep readers typed so the refusal does not cascade into a guard.
                state_type(s, &scope, shapes).unwrap_or(Ty::Unknown)
            } else if let Some(e) = initializer_scope(c, i, &scope, shapes) {
                sink.push(e);
                Ty::Unknown
            } else {
                sink.keep(state_type(s, &scope, shapes))
            };
            // Duplicate declarations were refused above. Each initializer sees
            // only earlier slots, without copying their names and types again.
            scope.push_name((s.name.clone(), Ref::Slot(i as u32), t.clone()));
            ct.slots.push(t);
        }
    }
    // Actions: parameters (declared or `?`), then refine slots from writes.
    ct.actions.reserve(c.actions.len());
    for (ai, a) in c.actions.iter().enumerate() {
        let mut params = Vec::with_capacity(a.params.len());
        for p in &a.params {
            params.push(match &p.ty {
                Some(t) => sink.keep(shapes.resolve_value_with(t, || match a.is_authored() {
                    true => format!("parameter `{}` of action `{}`", p.name, a.name),
                    false => format!("parameter {} of `{}`", params.len() + 1, shown(&a.name)),
                })),
                None => (inferred.get(ai))
                    .and_then(|action| action.get(params.len()))
                    .cloned()
                    .unwrap_or(Ty::Unknown),
            });
        }
        ct.actions.push(params);
    }
    // Sends and assignments can type keys and empty state after a derive first reads them.
    ct.derives = vec![Ty::Unknown; c.derives.len()];
    let names = crate::actions::Names::new(c);
    names.discover_keys(&mut ct);
    // Seed row state before typing its readers. Check the initializers once their own
    // dependencies have settled (LLP 1088 D6).
    let _ = infer_owned_state_initializers(c, &mut ct, types, expansion);
    let derives = derives::Dependencies::new(c);
    let handlers = Handlers::new(c, expansion.expanded);
    super::mutations::bind_replies(c, &mut ct, &handlers);
    let settle = |ct: &mut ComponentTypes, sink: &mut Sink| {
        for _ in 0..(c.states.len() + c.mutations.len() + 2) {
            derives.settle(c, ct, types);
            if ct.send_keys.is_empty() && ct.slots.iter().all(Ty::is_complete) {
                break;
            }
            let (slots_changed, keys_changed) = probe_writes(&names, ct, types);
            if !slots_changed && !keys_changed {
                break;
            }
            if keys_changed {
                super::mutations::bind_keys(c, ct, &handlers);
                crate::calls::refine(c, ct, types, &handlers);
            }
            revisit_initializers(c, ct, types, owners, sink);
        }
    };
    settle(&mut ct, sink);
    let scope = types.component_scope(c, &ct);
    let after_derives = sink.errors.len();
    let mut resource_args = Vec::with_capacity(c.resources.len());
    for r in &c.resources {
        let (each, errors) = crate::each::args_scope(r, &scope, shapes);
        errors.into_iter().for_each(|e| sink.push(e));
        let scope = each.as_ref().unwrap_or(&scope);
        let args: Vec<Ty> = r
            .args
            .iter()
            .enumerate()
            .map(|(i, arg)| sink.keep(crate::source_argument(arg, i, &r.source, scope, shapes)))
            .collect();
        resource_args.push(args);
    }
    let has_owned_states = owners.is_some_and(|o| o.iter().any(|x| *x != Owner::Root));
    sink.keep_unit(infer_owned_state_initializers(c, &mut ct, types, expansion));
    // Handler call sites give untyped parameters their types.
    // Row initializers have just resolved the lifted child slots. Curried
    // action-prop arguments must see those types too, not the earlier scope.
    let mut scope = if has_owned_states {
        types.component_scope(c, &ct)
    } else {
        scope
    };
    let mut handler_errors = HandlerErrors::default();
    let check_actions = !c.actions.is_empty() || has_owned_states;
    // Each further pass needs a write to have supplied another slot type.
    for _ in 0..=c.states.len() {
        // A handler supplied by a prop still needs its event checked.
        handler_errors.visits = Visits::new(&expansion.repeats);
        handler_errors.diagnostics.clear();
        handler_errors.miscounted.clear();
        if let Err(e) = refine_params_from_view(
            &c.view,
            &scope,
            c,
            &handlers,
            &mut ct,
            shapes,
            &mut handler_errors,
        ) {
            handler_errors.diagnostics.push(e);
        }
        if !check_actions {
            break;
        }
        // A mutation runs its completion in the root scope, even when the
        // action takes no captures and needs no wrapper (LLP 1191).
        for (target, _) in c.mutations.iter().flat_map(|m| m.continuations()) {
            if let Some(&ai) = handlers.actions.get(target.as_str()) {
                handlers.refine_siblings(ai, &c.actions[ai].body, &scope, shapes, &mut ct);
            }
        }
        refine_framed_tasks(
            c,
            expansion,
            &scope,
            &handlers,
            &mut ct,
            types,
            &mut handler_errors,
        );
        crate::calls::refine(c, &mut ct, types, &handlers);
        share_captures(c, &mut ct, &handlers);

        // A handler can type a write that completes a select's value or the
        // subject of an arm. Revisit its handlers and tasks with the new scope.
        let retry = handlers.late_select.replace(false)
            || !handler_errors.diagnostics.is_empty()
            || !handler_errors.miscounted.is_empty()
            || ct.actions.iter().flatten().any(|t| !t.is_complete());
        let slots = retry.then(|| ct.slots.clone());
        settle(&mut ct, sink);
        if slots.is_none_or(|before| before == ct.slots) {
            break;
        }
        scope = types.component_scope(c, &ct);
    }
    for error in handler_errors.diagnostics {
        sink.push(error);
    }
    if check_actions {
        // Give the handler's arity refusal before its body reads an untyped
        // parameter. Analysis checks typed handlers except for a select's ID.
        for (ai, e) in &handler_errors.miscounted {
            if e.id != "analyze-handler-arity" || !ct.actions[*ai].iter().all(Ty::is_complete) {
                sink.push(e.clone());
            }
        }
        if has_owned_states && scope.send_keys != ct.send_keys {
            sink.keep_unit(infer_owned_state_initializers(c, &mut ct, types, expansion));
        }
        super::mutations::check_handlers(c, &ct, &handlers, sink);
        scope = types.component_scope(c, &ct);
        let curried = expansion
            .expanded
            .map(|e| &e.curried_args)
            .filter(|args| !args.is_empty());
        let binding_scope = curried.map(|_| scope.clone());
        let mut reports = BTreeMap::new();
        for (slot, owner) in c.states.iter().zip(owners.unwrap_or_default()) {
            if let (Some(key), Owner::Arm { tag, arm }) =
                (slot.name.strip_prefix("@report:"), owner)
            {
                reports.insert(format!("@read:{key}"), (*tag, *arm));
            }
        }
        let binding_owners: Vec<_> = curried
            .into_iter()
            .flat_map(|args| args.values().map(|(_, owner)| *owner))
            .chain(reports.values().map(|&(tag, arm)| Owner::Arm { tag, arm }))
            .collect();
        let binding_arms = checks::owned_scopes(c, &ct, types, &binding_owners, &expansion.repeats);
        let calls = crate::calls::Bindings {
            curried: curried
                .into_iter()
                .flatten()
                .filter_map(|(name, (arg, owner))| {
                    let scope = match *owner {
                        Owner::Root | Owner::Instance => binding_scope.as_ref(),
                        Owner::Arm { tag, arm } => binding_arms.get(&(tag, arm)),
                    }?;
                    Some((name.as_str(), (arg, scope)))
                })
                .collect(),
            component_params: &expansion.component_params,
        };
        for (ai, a) in c.actions.iter().enumerate() {
            scope.enter_body(a, &ct.actions[ai]);
            crate::properties::check_requires_list(&a.requires, &scope, shapes, sink);
            let frame = reports
                .get(&a.name)
                .and_then(|key| binding_arms.get(key))
                .unwrap_or(&scope);
            let written =
                crate::actions::check_body(a, frame, &names, &mut ct, shapes, &calls, sink);
            if !a.params.is_empty() {
                scope.pop();
            }
            scope.retype_written(c, &ct, &written);
        }
        scope.leave_action();
    }
    // Keep derive causes before errors from resources and actions that read them.
    let later_errors = sink.errors.split_off(after_derives);
    derives.check(c, &mut ct, &mut scope, types, sink);
    for e in later_errors {
        sink.push(e);
    }
    // The seam's signatures (LLP 1027 D2): every resource's arguments against
    // the final scope, unified with the sends' (recorded as their bodies were
    // checked). One source, one signature.
    if !c.resources.is_empty() {
        for (i, r) in c.resources.iter().enumerate() {
            let result = crate::each::answer(r, &ct.resources[i]);
            let args = crate::each::args_scope(r, &scope, shapes).0;
            let arguments = args.as_ref().unwrap_or(&scope);
            let gate = if let Some(pages) = &r.pages {
                sink.keep_unit(crate::pages::check_next(pages, &result, &scope, shapes));
                &scope
            } else {
                arguments
            };
            sink.keep_unit(crate::each::gate(r, gate, shapes));
            // An argument that failed above is reported there, once.
            let params: Vec<Ty> = r
                .args
                .iter()
                .zip(&resource_args[i])
                .enumerate()
                .map(|(j, (arg, before))| match before {
                    Ty::Unknown => Ty::Unknown,
                    // A `threshold` is a literal.
                    before if j > 0 && r.source == "exactGeometry" => before.clone(),
                    _ => {
                        // A write since may have given its branches two types.
                        let t = sink.keep(infer(arg, arguments, shapes));
                        let t =
                            crate::declared::argument(arg, j, &r.source, &t, arguments, shapes)
                                .unwrap_or(t);
                        // Every write has now typed the slots; what is still
                        // `?` here has no plan type (a source's parameter
                        // is not filled in by another site).
                        if t != Ty::Unknown && !t.is_complete() {
                            sink.push(TypeError::new("type-cannot-infer", format!(
                                    "cannot infer the type of this argument to `{}`: it is `{t}` after every write",
                                    r.source
                                ), arg.span()));
                        }
                        t
                    }
                })
                .collect();
            sink.keep_unit(
                crate::account::resource(r, &result, shapes)
                    .and_then(|()| record_source(&mut ct, &r.source, params, result, r.span)),
            );
        }
        // @ref LLP 1048.003 D6 — a placeholder is a source call over values:
        // the build answers it once for every launch, so its arguments read
        // no state, and its answer is the resource's shape.
        for (i, r) in c.resources.iter().enumerate() {
            let Some(p) = &r.placeholder else { continue };
            // @ref LLP 1054.000.002 D2 — `empty(field=value, …)` is the
            // compiler's constant, not a source.
            if p.source == crate::placeholder::EMPTY {
                if let Err(errors) =
                    crate::placeholder::for_resource(r, &ct.resources[i], p, shapes)
                {
                    for e in errors {
                        sink.push(e);
                    }
                }
                continue;
            }
            // `else Row(title="…")`: a shape's call builds a record, and a placeholder is a
            // source's.
            if shapes.declared.contains(&p.source) {
                sink.push(TypeError::new("type-placeholder-shape", format!(
                        "`{}`'s placeholder calls a shape: write `else empty(field=…)`, the shape's zero with `field=constant` overrides",
                        r.name
                    ), p.span));
                continue;
            }
            if shapes.fns.contains_key(&p.source) {
                sink.push(TypeError::new("type-placeholder-fn", format!(
                        "`{}`'s placeholder calls a `fn`, and a placeholder is a source's answer: write `else empty(field=…)`, the shape's zero with `field=constant` overrides",
                        r.name
                    ), p.span));
                continue;
            }
            if let Some((name, span)) = p.args.iter().find_map(|a| reads_state(a, &scope)) {
                sink.push(TypeError::new("type-placeholder-reads", format!(
                        "`{}`'s placeholder reads `{name}`: a placeholder's arguments are values, answered once at build",
                        r.name
                    ), span));
                continue;
            }
            let values = Scope::default();
            let params = p
                .args
                .iter()
                .enumerate()
                .map(|(i, arg)| {
                    sink.keep(crate::source_argument(arg, i, &p.source, &values, shapes))
                })
                .collect();
            let result = crate::each::answer(r, &ct.resources[i]);
            sink.keep_unit(
                crate::account::other(&p.source, p.span)
                    .and_then(|()| record_source(&mut ct, &p.source, params, result, p.span)),
            );
        }
    }
    // A slot or parameter left `?` by a refusal above is not news.
    let failed = !sink.errors.is_empty();
    for (i, s) in c.states.iter().enumerate() {
        if !ct.slots[i].is_complete() && !(failed && ct.slots[i] == Ty::Unknown) {
            sink.push(TypeError::new(
                "type-cannot-infer",
                format!(
                    "cannot infer the type of `{}`: nothing writes a value into it",
                    s.name
                ),
                s.span,
            ));
        }
    }
    let mut said = Vec::new();
    for (ai, a) in c.actions.iter().enumerate() {
        // Said at its handler, above, or at what leaves a `bind`'s `select` untyped, below.
        if handler_errors.miscounted.iter().any(|(i, _)| *i == ai) || is_bind_setter(&a.name) {
            continue;
        }
        for (i, p) in a.params.iter().enumerate() {
            let t = &ct.actions[ai][i];
            if t.is_complete() || (failed && *t == Ty::Unknown) || said.contains(&p.name) {
                continue;
            }
            if p.name.starts_with(CAPTURE) {
                // For a partial list or option, prefer the refusal at the
                // parameter that needs an annotation (LLP 1089 D7).
                said.push(p.name.clone());
                sink.push(untyped_capture(c, &p.name, p.span).dependent_if(*t != Ty::Unknown));
                continue;
            }
            sink.push(TypeError::new("type-cannot-infer", format!("cannot infer the type of parameter `{}`; write `{}: <type>` or call the action from a handler", p.name, p.name), p.span));
        }
    }
    // A child's `provide` section and the view type. The expanded root's
    // section is checked with its uses (`check_root`), after expansion,
    // to preserve action invocation diagnostics (LLP 1006 §3).
    if owners.is_none() {
        for b in c.provider_bindings() {
            sink.keep(infer(&b.expr, &scope, shapes));
        }
    }
    super::mutations::check_owners(c, &scope, shapes, sink);
    sink.visits = Visits::new(&expansion.repeats);
    check_view(&c.view, &scope, shapes, sink);
    sink.visits = Visits::default();
    super::tasks::check_tasks(c, &scope, shapes, sink);
    super::tasks::sequences::check(c, owners.is_some(), &scope, shapes, sink);
    crate::properties::check_component_properties(c, &ct, &scope, shapes, sink);
    ct
}

impl Scope {
    fn enter_body(&mut self, action: &contract_syntax::Action, params: &[Ty]) {
        if !action.params.is_empty() {
            self.push(
                action
                    .params
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (p.name.clone(), Ref::Param(i as u32), params[i].clone()))
                    .collect(),
            );
        }
        // A report has an action body for lowering, but may only read pure expressions.
        self.action = !action.name.starts_with("@read:");
    }

    fn push_name(&mut self, name: (String, Ref, Ty)) {
        let last = self
            .frames
            .len()
            .checked_sub(1)
            .expect("initializer scope frame");
        self.push_name_at(last, name);
    }

    /// Change the type of the bottom frame's `index`th name in place.
    pub(crate) fn retype(&mut self, index: usize, ty: Ty) {
        Arc::make_mut(&mut self.frames[0]).names[index].2 = ty;
    }

    // Only slots can change while checking a body, and only the ones it
    // assigns (`written`). Refresh those between bodies, where a fresh
    // component scope would have observed the preceding writes; every other
    // slot's type is still the one this scope holds.
    fn retype_written(&mut self, c: &Component, ct: &ComponentTypes, written: &[usize]) {
        let first = c.props.len() + c.injects.len();
        for &i in written {
            if self.frames[0].names[first + i].2 != ct.slots[i] {
                self.retype(first + i, ct.slots[i].clone());
            }
        }
        #[cfg(test)]
        crate::scope_tests::all_slots_retyped(self, c, ct);
    }
}

/// An action prop or inject named like an app `fn`, where the component calls
/// that name in an expression: `subst_expr` can replace the call's head
/// with the supplied name, although the checker resolved the app fn. A
/// handler's own call (`press=name(…)`) is the action's both ways, and a
/// name only handlers use, or nothing does, clashes with nothing.
fn hides_fn(c: &Component, p: &Param, ty: &Ty, kind: &str, shapes: &Shapes) -> Option<TypeError> {
    if !matches!(ty, Ty::Action(_)) || !shapes.fns.contains_key(&p.name) {
        return None;
    }
    let call = expression_call(c, &p.name)?;
    let name = &p.name;
    let mut chars = name.chars();
    let on: String = chars
        .next()
        .map(|c| c.to_ascii_uppercase())
        .into_iter()
        .chain(chars)
        .collect();
    let what = format!("action {kind} `{name}` (as in `on{on}`)");
    Some(TypeError::new("type-prop-hides-fn", format!(
            "rename the {what} or `fn {name}`: in `{}` the call `{name}(…)` at line {} cannot be both the {kind} and the fn",
            c.name, call.line
        ), p.span))
}

/// The first call of `name` in the component's derives, states, provides or
/// view that is not a handler's own (`press=name(…)`): a handler's arguments count,
/// as does a use's argument. Expression binders protect call heads from
/// substitution; node binders rename only value references, so calls under
/// a node `for` or `match` still count.
fn expression_call(c: &Component, name: &str) -> Option<Span> {
    fn in_expr(e: &Expr, name: &str) -> Option<Span> {
        first_free(e, &|n, _| n == name, &mut |_| false).map(|(_, span)| span)
    }
    fn in_nodes(nodes: &[Node], name: &str) -> Option<Span> {
        Node::walk(nodes).find_map(|n| match n {
            Node::Element {
                positional, attrs, ..
            } => positional
                .iter()
                .find_map(|e| in_expr(e, name))
                .or_else(|| {
                    attrs.iter().find_map(|a| {
                        let (action, switch) = contract_syntax::switched_handler(&a.name, &a.value);
                        let condition = switch.and_then(|s| in_expr(s.condition, name));
                        condition.or_else(|| match action {
                            Expr::Call(n, args, _) if n == name && handler_attr(&a.name) => {
                                args.iter().find_map(|e| in_expr(e, name))
                            }
                            value => in_expr(value, name),
                        })
                    })
                }),
            n => n.exprs().find_map(|e| in_expr(e, name)),
        })
    }
    c.derives
        .iter()
        .chain(&c.states)
        .chain(c.provider_bindings())
        .find_map(|b| in_expr(&b.expr, name))
        .or_else(|| in_nodes(&c.view, name))
}

/// The attributes whose value is a handler: an action named, or called
/// with its leading arguments (lowering's `AttrTarget::Handler`).
pub(crate) fn handler_attr(name: &str) -> bool {
    crate::payload::HANDLERS.contains(&name)
}

/// Whether `name` is the action that `bind=` writes.
pub(crate) fn is_bind_setter(name: &str) -> bool {
    name.starts_with("@__bind_")
}

/// Keep only inferred slot and key types. Report errors once both have settled.
fn probe_writes(
    names: &crate::actions::Names<'_>,
    ct: &mut ComponentTypes,
    types: &Types,
) -> (bool, bool) {
    let mut probe = ct.clone();
    let mut scratch = Sink::default();
    let c = names.c;
    let mut scope = types.component_scope(c, &probe);
    for (ai, a) in c.actions.iter().enumerate() {
        scope.enter_body(a, &probe.actions[ai]);
        let written = crate::actions::check_body(
            a,
            &scope,
            names,
            &mut probe,
            &types.shapes,
            &Default::default(),
            &mut scratch,
        );
        if !a.params.is_empty() {
            scope.pop();
        }
        scope.retype_written(c, &probe, &written);
    }
    let changed = (probe.slots != ct.slots, probe.send_keys != ct.send_keys);
    ct.send_keys = probe.send_keys;
    ct.slots = probe.slots;
    changed
}

#[derive(Default)]
struct HandlerErrors {
    visits: Visits,
    diagnostics: Vec<TypeError>,
    // Suppress an untyped parameter only when the handler supplied the wrong count.
    miscounted: Vec<(usize, TypeError)>,
}

fn refine_params_from_view(
    nodes: &[Node],
    scope: &Scope,
    c: &Component,
    names: &Handlers<'_>,
    ct: &mut ComponentTypes,
    shapes: &Shapes,
    errors: &mut HandlerErrors,
) -> Result<(), TypeError> {
    if !errors.visits.first(nodes, scope) {
        return Ok(());
    }
    for n in nodes {
        match n {
            Node::Children { .. } => {}
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } => {
                refine_element_handlers(tag, attrs, scope, c, names, ct, shapes, errors)?;
                refine_params_from_view(children, scope, c, names, ct, shapes, errors)?;
            }
            Node::Use { children, .. } => {
                refine_params_from_view(children, scope, c, names, ct, shapes, errors)?;
            }
            Node::When {
                then, otherwise, ..
            } => {
                refine_params_from_view(then, scope, c, names, ct, shapes, errors)?;
                refine_params_from_view(otherwise, scope, c, names, ct, shapes, errors)?;
            }
            Node::Each {
                var,
                index,
                list,
                body,
                ..
            } => refine_each(
                var,
                index.as_deref(),
                list,
                body,
                scope,
                c,
                names,
                ct,
                shapes,
                errors,
            )?,
            Node::Match {
                subject,
                some,
                none,
                ..
            } => refine_match(subject, some, none, scope, c, names, ct, shapes, errors)?,
            Node::MatchArms {
                subject,
                outcome,
                arms,
                ..
            } => refine_match_arms(
                subject,
                outcome.as_deref(),
                arms,
                scope,
                c,
                names,
                ct,
                shapes,
                errors,
            )?,
            Node::Let {
                name, value, body, ..
            } => refine_let(name, value, body, scope, c, names, ct, shapes, errors)?,
            Node::WithStyle { body, .. } | Node::Section { body, .. } => {
                refine_params_from_view(body, scope, c, names, ct, shapes, errors)?;
            }
            Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn refine_call_args(
    ai: usize,
    args: &[Expr],
    scope: &Scope,
    c: &Component,
    names: &Handlers<'_>,
    ct: &mut ComponentTypes,
    shapes: &Shapes,
    errors: &mut HandlerErrors,
) {
    let action = &c.actions[ai];
    if names.refine_siblings(ai, &action.body, scope, shapes, ct) {
        errors.visits.changed();
    }
    // A later write may type the arm that supplies an argument. Keep refining
    // independent arguments and report only the errors of the last pass.
    for ((arg, p), ty) in args.iter().zip(&action.params).zip(&mut ct.actions[ai]) {
        let t = match infer(arg, scope, shapes) {
            Ok(t) => t,
            Err(e) => {
                errors.diagnostics.push(e);
                continue;
            }
        };
        if ty.contains_enum() || (p.ty.is_some() && ty.contains_list_maximum()) {
            if !checks::accepts_expr(ty, arg, &t, scope, shapes) {
                let name = shown(&action.name);
                let hint = super::enums::rejection(ty, arg);
                errors.diagnostics.push(TypeError::new(
                    "type-argument",
                    format!("`{name}` expects `{ty}`, given `{t}`{hint}"),
                    arg.span(),
                ));
            }
        } else if let Some(u) = ty.unify(&t).filter(|u| u != ty) {
            errors.visits.changed();
            *ty = u;
        }
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn refine_element_handlers(
    tag: &str,
    attrs: &[contract_syntax::Attr],
    scope: &Scope,
    c: &Component,
    names: &Handlers<'_>,
    ct: &mut ComponentTypes,
    shapes: &Shapes,
    errors: &mut HandlerErrors,
) -> Result<(), TypeError> {
    let control = contract_syntax::input_control(tag, attrs);
    let checkbox = control == Some("checkbox");
    let payload_control = contract_syntax::payload_control(tag, attrs);
    let field = payload_control == Some("field");
    let file = control == Some("file");
    if file
        && (attrs.iter())
            .any(|a| a.name == "webkitdirectory" && !matches!(a.value, Expr::Bool(false, _)))
    {
        shapes
            .keeps_paths
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let range = control == Some("range");
    let choice = match payload_control {
        Some("select multiple" | "date multiple") => Ty::List(Box::new(Ty::String)),
        Some("select") => crate::ids::choice_ty(attrs, scope, shapes),
        _ => Ty::String,
    };
    if choice == Ty::Unknown {
        names.late_select.set(true);
    }
    let bound_type = tag == "input"
        && attrs.iter().any(|a| {
            a.name == "type"
                && !matches!(a.value, Expr::Str(..))
                && !contract_syntax::text_input_type(&a.value)
        });
    for a in attrs {
        if tag == "select" && a.name == "select" {
            return err(
                "type-handler-event",
                "`select` uses `change=handler` when an option is chosen (receiving the option's `value`); `select=` is the text-selection event (`MarkdownSelection` / `InputEvent`)",
                a.span,
            );
        }
        if shapes.is_host_handler(tag, a) {
            let action = contract_syntax::switched_handler(&a.name, &a.value).0;
            let (name, args): (&str, &[Expr]) = match action {
                Expr::Ident(n, _) => (n, &[]),
                Expr::Call(n, args, _) => (n, args),
                _ => continue,
            };
            if let Some(ai) = names.actions.get(name).copied() {
                refine_call_args(ai, args, scope, c, names, ct, shapes, errors);
                if bound_type
                    && matches!(a.name.as_str(), "change" | "input")
                    && args.len() < ct.actions[ai].len()
                    && ct.actions[ai].last().is_some_and(|t| !t.is_complete())
                {
                    return err(
                        "type-cannot-infer",
                        format!(
                            "cannot infer what `{}=` carries to `{name}`: this `input`'s `type` is neither a literal nor a choice between text fields' (`shown ? \"text\" : \"password\"`)",
                            a.name
                        ),
                        attrs
                            .iter()
                            .find(|t| t.name == "type")
                            .map_or(a.span, |t| t.span),
                    );
                }
                let event = contract_syntax::typed_event(&a.name, payload_control);
                let mut payload = match a.name.as_str() {
                    _ if matches!(event, "framenavigate" | "framemessage") => vec![],
                    "change" | "input" if bound_type => vec![],
                    "change" | "input" if checkbox => vec![Ty::Bool],
                    "change" | "input" if range => vec![Ty::Number],
                    "change" | "input" if choice != Ty::String => vec![choice.clone()],
                    "change" | "input" if file => {
                        vec![Ty::List(Box::new(Ty::Record("Picked".into())))]
                    }
                    "change"
                    | "input"
                    | "compositionstart"
                    | "compositionend"
                    | "keydown"
                    | "key"
                    | "keycapture"
                    | "keyup"
                    | "-exact-detent-change"
                    | "message"
                    | "navigate"
                    | "error"
                    | "pictureinpictureerror" => vec![Ty::String],
                    "timeupdate" | "durationchange" => vec![Ty::Number],
                    // The action can take the second or the speed, or leave it.
                    "playing" | "ratechange" if ct.actions[ai].len() > args.len() => {
                        vec![Ty::Number]
                    }
                    "hover"
                    | "fullscreenchange"
                    | "accessibilityfocuschange"
                    | "truncationchange" => {
                        vec![Ty::Bool]
                    }
                    "select" if field => vec![Ty::Record("InputEvent".into())],
                    "select" => vec![Ty::Record("MarkdownSelection".into())],
                    "scroll" | "pan" | "panrelease" | "detentrelease" | "heightrelease"
                    | "resize" => vec![Ty::Number, Ty::Number],
                    "pinch" | "pinchrelease" | "zoomend" => vec![Ty::Number; 3],
                    "transformgeometry" => vec![Ty::Number; 4],
                    "transformrelease" => vec![Ty::Number; 6],
                    "reorderdrop" => {
                        let taken = ct.actions[ai].get(args.len()..).unwrap_or_default();
                        let keys = matches!(taken.first(), Some(Ty::List(_)));
                        let item = if keys {
                            Ty::List(Box::new(Ty::String))
                        } else {
                            Ty::String
                        };
                        vec![item, Ty::Option(Box::new(Ty::String))]
                    }
                    _ => vec![],
                };
                if matches!(event, "press" | "delete")
                    && args.is_empty()
                    && Ty::list_action(&ct.actions[ai])
                {
                    payload.push(ct.actions[ai][0].clone());
                } else if let Some(record) = crate::event_record(event) {
                    let n = args.len() + payload.len() + 1;
                    let fits = ct.actions[ai].len() == n
                        && match &ct.actions[ai][n - 1] {
                            Ty::Unknown => true,
                            Ty::Record(r) => crate::event_hands(event, r),
                            _ => false,
                        };
                    let record = match ct.actions[ai].last() {
                        Some(Ty::Record(name)) if fits => name.as_str(),
                        _ => record,
                    };
                    if fits
                        && matches!(event, "dblclick" | "panrelease" | "hover" | "imageload")
                        && shapes.declared.contains(record)
                    {
                        return err(
                            "type-handler-payload",
                            format!("`{}` supplies the built-in `{record}`. Please rename the app's `{record}` type to read the event, or omit the event parameter.", a.name),
                            a.span,
                        );
                    }
                    if fits {
                        let last = &ct.actions[ai][n - 1];
                        payload.push(match last {
                            Ty::Unknown => Ty::Record(record.into()),
                            _ => last.clone(),
                        });
                    }
                }
                let counted = args.len() + payload.len() == ct.actions[ai].len();
                let unknown = payload.is_empty()
                    && bound_type
                    && matches!(a.name.as_str(), "change" | "input");
                if let (false, Some(ty @ Ty::Id(..))) = (counted, payload.first()) {
                    let message = format!(
                        "declare `{}` with the arguments written in `{}=`, then `value: {ty}`, the `select`'s new value, and optionally `event: InputEvent`",
                        shown(name),
                        a.name
                    );
                    errors
                        .miscounted
                        .push((ai, TypeError::new("type-handler-payload", message, a.span)));
                } else if !counted && !unknown && !errors.miscounted.iter().any(|(i, _)| *i == ai) {
                    let params: Vec<(String, Ty)> = (c.actions[ai].params.iter())
                        .map(|p| p.name.clone())
                        .zip(ct.actions[ai].iter().cloned())
                        .collect();
                    let arg_types: Vec<Option<Ty>> =
                        args.iter().map(|x| infer(x, scope, shapes).ok()).collect();
                    let message = crate::handler_arity_message(
                        &a.name,
                        payload_control,
                        name,
                        args,
                        &params,
                        &arg_types,
                    );
                    let (id, span) = ("analyze-handler-arity", a.span);
                    errors
                        .miscounted
                        .push((ai, TypeError::new(id, message, span)));
                }
                let start = ct.actions[ai].len().saturating_sub(payload.len());
                for (offset, ty) in payload.into_iter().enumerate() {
                    let last = start + offset;
                    if args.len() < ct.actions[ai].len() && last < ct.actions[ai].len() {
                        let declared = ct.actions[ai][last].clone();
                        let bounded = c.actions[ai].params[last].ty.is_some()
                            && declared.contains_list_maximum();
                        let Some(unified) = declared.unify(&ty).filter(|_| {
                            !(declared.contains_enum()
                                || bounded
                                || super::ids::contains(&declared))
                                || checks::can_unify(&declared, &ty)
                        }) else {
                            if !counted {
                                continue;
                            }
                            let message = crate::payload::payload_type_message(
                                &a.name,
                                payload_control,
                                &c.actions[ai],
                                last,
                                (&ty, &declared),
                            );
                            return err("type-handler-payload", message, a.span);
                        };
                        if !bounded && declared != unified {
                            errors.visits.changed();
                            ct.actions[ai][last] = unified;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn refine_each(
    var: &str,
    index: Option<&str>,
    list: &Expr,
    body: &[Node],
    scope: &Scope,
    c: &Component,
    names: &Handlers<'_>,
    ct: &mut ComponentTypes,
    shapes: &Shapes,
    errors: &mut HandlerErrors,
) -> Result<(), TypeError> {
    if let Ok(Ty::List(item) | Ty::BoundedList(item, _)) = infer(list, scope, shapes) {
        let mut inner = scope.clone();
        inner.push_each(var, index, *item);
        refine_params_from_view(body, &inner, c, names, ct, shapes, errors)?;
    } else {
        names.skip(body);
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn refine_match(
    subject: &Expr,
    some: &(String, Nodes),
    none: &[Node],
    scope: &Scope,
    c: &Component,
    names: &Handlers<'_>,
    ct: &mut ComponentTypes,
    shapes: &Shapes,
    errors: &mut HandlerErrors,
) -> Result<(), TypeError> {
    if let Ok(Ty::Option(item)) = infer(subject, scope, shapes) {
        let mut inner = scope.clone();
        inner.push_region(Some((some.0.clone(), Ref::Bound(0), *item)));
        refine_params_from_view(&some.1, &inner, c, names, ct, shapes, errors)?;
    } else {
        names.skip(&some.1);
    }
    let mut none_scope = scope.clone();
    none_scope.push_region(None);
    refine_params_from_view(none, &none_scope, c, names, ct, shapes, errors)
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn refine_match_arms(
    subject: &Expr,
    outcome: Option<&contract_syntax::ast::vnext::OutcomeSubject>,
    arms: &[contract_syntax::ViewMatchArm],
    scope: &Scope,
    c: &Component,
    names: &Handlers<'_>,
    ct: &mut ComponentTypes,
    shapes: &Shapes,
    errors: &mut HandlerErrors,
) -> Result<(), TypeError> {
    let kind = crate::match_arms::classify(subject, outcome, scope, shapes)
        .unwrap_or(crate::match_arms::MatchKind::Unknown);
    for arm in arms {
        let mut inner = scope.clone();
        inner.push_region(None);
        let binds = crate::match_arms::arm_bindings_lenient(&kind, &arm.pattern, shapes);
        if !binds.is_empty() {
            inner.push(
                binds
                    .into_iter()
                    .enumerate()
                    .map(|(i, (b, t))| (b, Ref::Local(i as u32), t))
                    .collect(),
            );
        }
        refine_params_from_view(&arm.body, &inner, c, names, ct, shapes, errors)?;
    }
    Ok(())
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn refine_let(
    name: &str,
    value: &Expr,
    body: &[Node],
    scope: &Scope,
    c: &Component,
    names: &Handlers<'_>,
    ct: &mut ComponentTypes,
    shapes: &Shapes,
    errors: &mut HandlerErrors,
) -> Result<(), TypeError> {
    let ty = infer(value, scope, shapes).unwrap_or(Ty::Unknown);
    let mut inner = scope.clone();
    inner.push(vec![(name.to_owned(), Ref::Local(0), ty)]);
    refine_params_from_view(body, &inner, c, names, ct, shapes, errors)
}

/// A state's initializer's type. A declared type (`state n: number = …`,
/// LLP 1116.015 D2) is checked here, where a refusal can name the state.
pub(crate) fn state_type(s: &Binding, scope: &Scope, shapes: &Shapes) -> Result<Ty, TypeError> {
    let Expr::Typed(value, declared, _) = &s.expr else {
        return infer(&s.expr, scope, shapes).map(without_inferred_maxima);
    };
    // A substituted input bounds the initial value alone. Later writes
    // are constrained by a list maximum declared on the state itself.
    if let Some(input) = shapes.defaulted_inputs.get(&declared.span()) {
        return Ok(without_inferred_maxima(input.clone()));
    }
    let declared = shapes.resolve_value_with(declared, || format!("state `{}`", shown(&s.name)))?;
    let t = infer(value, scope, shapes)?;
    super::fits(&declared, &t, value, scope, shapes).ok_or_else(|| {
        TypeError::new(
            "type-state-initializer",
            super::enums::initializer_error(&s.name, &declared, value, &t),
            value.span(),
        )
    })
}

fn without_inferred_maxima(ty: Ty) -> Ty {
    match ty {
        Ty::List(inner) | Ty::BoundedList(inner, _) => {
            Ty::List(Box::new(without_inferred_maxima(*inner)))
        }
        Ty::Option(inner) => Ty::Option(Box::new(without_inferred_maxima(*inner))),
        ty => ty,
    }
}

/// Normalization puts dependencies before their readers. A state still
/// following its reader belongs to the same cycle (LLP 1172.013 E2).
/// Leave unknown names to inference for its near-name suggestion.
pub(crate) fn initializer_scope(
    c: &Component,
    i: usize,
    scope: &Scope,
    shapes: &Shapes,
) -> Option<TypeError> {
    let state = c.states[i].name.split('#').next().unwrap_or_default();
    let declared = |name: &str| {
        c.states[i..].iter().any(|s| s.name == name)
            || c.derives.iter().any(|d| d.name == name)
            || c.resources.iter().any(|r| r.name == name)
            || c.mutations.iter().any(|m| m.name == name)
            || c.actions.iter().any(|a| a.name == name)
    };
    // A call's name resolves as `infer` resolves it: `failed`/`pending`, a
    // record's constructor and a file `fn` come before the component's
    // names, and of those only an action is callable; any other name a
    // call makes is the roster's (`state length = length("abc")`).
    let calls = |name: &str, span: Span| {
        !contract_syntax::scope::STATUS_CALLS.contains(&name)
            && !crate::records::is_record_call(name, shapes)
            && !shapes.fns.contains_key(name)
            && c.actions.iter().any(|a| a.name == name)
            && !shapes.unbound_calls.contains(&span)
            && scope.lookup(name).is_none()
    };
    let (name, span) = first_free(&c.states[i].expr, &calls, &mut |name| {
        scope.lookup(name).is_none() && declared(name)
    })?;
    let shown = name.split('#').next().unwrap_or_default();
    let reads = "State initializers run before resources answer and can read props, injects, static data and other states";
    let message = if c.resources.iter().any(|r| r.name == name) {
        let path = member_path(&c.states[i].expr, &name).unwrap_or_else(|| shown.to_string());
        format!(
            "`{shown}` is a resource. {reads}. Derive it from `{shown}`, or keep per-row state in a component used inside `for … in {path}`"
        )
    } else if c.derives.iter().any(|d| d.name == name) {
        format!(
            "`{shown}` is a derive. {reads}. Make `{state}` a derive too, or start it from a value and write it in an action"
        )
    } else if let Some(m) = c.mutations.iter().find(|m| m.name == name) {
        let fix = if m.mode == contract_syntax::MutationMode::Parallel {
            format!("Read `{shown}` in the view, or make `{state}` a derive")
        } else {
            format!("Write its answer into `{state}` from the mutation's `then` action")
        };
        format!("`{shown}` is a mutation. {reads}. {fix}")
    } else if c.actions.iter().any(|a| a.name == name) {
        format!("`{shown}` is an action. {reads}")
    } else if c.states[i].name == name {
        format!(
            "`{shown}` cannot initialize itself. Start it from a value and write it in an action"
        )
    } else {
        format!("The initializers for `{state}` and `{shown}` depend on each other, directly or through other states. Start one from a value and write it in an action")
    };
    let message = if shapes.route_components.contains(&c.name)
        && visit_request_reads(c, &c.states[i].name)
    {
        format!("{message}. For a visit request, initialize `{state}` from a route parameter or move the source to the root.")
    } else {
        message
    };
    Some(TypeError::new("type-initializer-scope", message, span))
}

fn visit_request_reads(c: &Component, state: &str) -> bool {
    use contract_syntax::inline::{device_fact, routes::collect_expr_idents};
    use std::collections::BTreeSet;
    let mut pending: BTreeSet<_> = c
        .resources
        .iter()
        .filter(|r| !device_fact(r))
        .flat_map(|r| r.request_reads())
        .collect();
    let mut bindings: BTreeMap<_, _> = c
        .derives
        .iter()
        .chain(&c.states)
        .map(|b| (b.name.as_str(), &b.expr))
        .collect();
    while let Some(name) = pending.pop_first() {
        if name == state {
            return true;
        }
        if let Some(expr) = bindings.remove(name.as_str()) {
            collect_expr_idents(expr, &mut BTreeSet::new(), &mut pending);
        }
    }
    false
}

/// The longest member chain in `e` rooted at `name`, as written (`board.cols`).
fn member_path(e: &Expr, name: &str) -> Option<String> {
    fn chain(e: &Expr) -> Option<String> {
        match e {
            Expr::Ident(n, _) => Some(n.split('#').next().unwrap_or_default().to_string()),
            Expr::Member(inner, field, _) => chain(inner).map(|c| format!("{c}.{field}")),
            _ => None,
        }
    }
    fn root(e: &Expr) -> Option<&str> {
        match e {
            Expr::Ident(n, _) => Some(n),
            Expr::Member(inner, _, _) => root(inner),
            _ => None,
        }
    }
    let mut best: Option<String> = None;
    for x in e.walk() {
        if let Some(c) = chain(x).filter(|_| matches!(x, Expr::Member(..)) && root(x) == Some(name))
        {
            if best.as_ref().is_none_or(|b| c.len() > b.len()) {
                best = Some(c);
            }
        }
    }
    best
}

/// A curried action reference, `action(args)`: the leading parameters
/// bound, the rest left to the event; its type is what remains.
pub(crate) fn action_call(
    name: &str,
    target: Ref,
    params: Option<&[Ty]>,
    args: &[Expr],
    span: Span,
    scope: &Scope,
    shapes: &Shapes,
) -> Result<Ty, TypeError> {
    let Some(params) = params else {
        for arg in args {
            let _ = infer(arg, scope, shapes)?;
        }
        return Ok(Ty::Action(None));
    };
    if args.len() > params.len() && !params.is_empty() {
        // A lifted action's captures lead both lists: the author wrote neither.
        let captures = scope.action_captures(target);
        return err(
            "type-arity",
            format!(
                "`{}` takes at most {} argument(s), given {}{}",
                shown(name),
                params.len().saturating_sub(captures),
                args.len().saturating_sub(captures),
                crate::shadows::note(name, Some(scope.component()), shapes)
            ),
            span,
        );
    }
    for (arg, pt) in args.iter().zip(params.iter()) {
        crate::calls::argument_type(name, arg, pt, scope, shapes, true)?;
    }
    Ok(Ty::Action(Some(
        params.iter().skip(args.len()).cloned().collect(),
    )))
}
