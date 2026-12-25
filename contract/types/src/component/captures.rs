//! The types that a component's hidden captures and its state initializers take from their uses.
use super::*;

/// Siblings that read the same capture share its type (LLP 1089 D7).
pub(super) fn share_captures(c: &Component, ct: &mut ComponentTypes) {
    let mut typed: BTreeMap<&str, Ty> = BTreeMap::new();
    for (a, params) in c.actions.iter().zip(&ct.actions) {
        for (p, t) in a.params.iter().zip(params) {
            if p.name.starts_with(CAPTURE) && t.is_complete() {
                typed.entry(&p.name).or_insert_with(|| t.clone());
            }
        }
    }
    if typed.is_empty() {
        return;
    }
    for (a, params) in c.actions.iter().zip(&mut ct.actions) {
        for (p, t) in a.params.iter().zip(params) {
            if let Some(u) = typed.get(p.name.as_str()).and_then(|known| t.unify(known)) {
                *t = u;
            }
        }
    }
}

/// The refusal of a hidden capture nothing typed: no action of its use is
/// bound or called. It names the prop's binding (`tell=note`) and the
/// action that calls the prop, never the capture, which no author wrote.
pub(super) fn untyped_capture(c: &Component, capture: &str, declared: Span) -> TypeError {
    let found = (c.actions.iter()).find_map(|a| Some((a, handed_on(&a.body, capture)?)));
    let message = match found {
        Some((a, (callee, _))) => {
            let (caller, callee) = (shown(&a.name), shown(callee));
            format!("cannot infer the type of what `{callee}` carries from this binding into `{caller}`, which calls it: bind `{caller}` to a handler or call it from one")
        }
        None => "cannot infer the type of what this action prop was curried with: bind the action that calls it to a handler or call it from one".into(),
    };
    let span = found.map_or(declared, |(_, (_, binding))| binding);
    TypeError::new("type-cannot-infer", message, span)
}

/// The call in `body` that hands `capture` on, as its callee and the
/// binding of the prop it calls through.
fn handed_on<'b>(body: &'b [Stmt], capture: &str) -> Option<(&'b str, Span)> {
    body.iter().find_map(|s| match s {
        Stmt::Call {
            action,
            args,
            binding,
            body,
            ..
        } => binding
            .filter(|_| (args.iter()).any(|x| matches!(x, Expr::Ident(n, _) if n == capture)))
            .map(|at| (action.as_str(), at))
            .or_else(|| handed_on(body, capture)),
        Stmt::If {
            then, otherwise, ..
        } => handed_on(then, capture).or_else(|| handed_on(otherwise, capture)),
        Stmt::Match { some, none, .. } => {
            handed_on(&some.1, capture).or_else(|| handed_on(none, capture))
        }
        Stmt::MatchArms { arms, .. } => arms.iter().find_map(|arm| handed_on(&arm.body, capture)),
        Stmt::Let { .. }
        | Stmt::Assign { .. }
        | Stmt::Command { .. }
        | Stmt::Send { .. }
        | Stmt::Refresh { .. }
        | Stmt::More { .. }
        | Stmt::Retry { .. } => None,
    })
}

/// The first name in `e` the component declares: state a placeholder's
/// arguments may not read (LLP 1048.003 D6).
pub(super) fn reads_state(e: &Expr, scope: &Scope) -> Option<(String, Span)> {
    first_free(e, &|_, _| false, &mut |name| scope.lookup(name).is_some())
}

pub(super) fn state_scope(c: &Component, ct: &ComponentTypes) -> Scope {
    let mut scope = Scope::default();
    let mut names: Vec<(String, Ref, Ty)> = c
        .props
        .iter()
        .enumerate()
        .map(|(i, p)| (p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()))
        .collect();
    for (j, p) in c.injects.iter().enumerate() {
        let i = c.props.len() + j;
        names.push((p.name.clone(), Ref::Prop(i as u32), ct.props[i].clone()));
    }
    scope.push(names);
    scope
}

/// An empty list or option can get its type from a write. Replay later
/// initializers in dependency order so copies and calls see the new type.
pub(super) fn revisit_initializers(
    c: &Component,
    ct: &mut ComponentTypes,
    types: &Types,
    owners: Option<&[Owner]>,
    sink: &mut Sink,
) {
    let mut scope = state_scope(c, ct);
    for (i, state) in c.states.iter().enumerate() {
        let root = owners
            .and_then(|owners| owners.get(i))
            .is_none_or(|owner| *owner == Owner::Root);
        if i > 0 && root && ct.slots[i] != Ty::Unknown {
            match state_type(state, &scope, &types.shapes) {
                Ok(ty) => {
                    if let Some(unified) =
                        super::super::fits(&ct.slots[i], &ty, &state.expr, &scope, &types.shapes)
                    {
                        ct.slots[i] = unified;
                    } else {
                        sink.push(TypeError::new(
                            "type-state-initializer",
                            format!(
                                "the initializer of `{}` has type {ty}, but its writes require {}",
                                state.name, ct.slots[i]
                            ),
                            state.expr.span(),
                        ));
                    }
                }
                Err(error) => sink.push(error),
            }
        }
        scope.push_name((state.name.clone(), Ref::Slot(i as u32), ct.slots[i].clone()));
    }
}
