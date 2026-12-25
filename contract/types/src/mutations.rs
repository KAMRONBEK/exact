//! A mutation's declaration: what it refreshes, and whether its mode takes
//! its `then`.

use super::{err, infer, ComponentTypes, Scope, Shapes, Sink, Ty, TypeError};
use contract_syntax::{Component, Expr, MutationDecl, MutationMode, Stmt};

/// Check mutation `m` of `c`.
pub(crate) fn check(c: &Component, m: &MutationDecl, sink: &mut Sink) {
    // @ref LLP 1161.000 D2 — a parallel mutation's replies land in any
    // order, so a `then` some of them armed would lose the others.
    if let (MutationMode::Parallel, Some((_, span))) = (m.mode, &m.then) {
        sink.push(TypeError::new("type-parallel-then", format!(
                "`{}` is `parallel`, which takes no `then`: its replies land in any order. Show a write through `refreshes`, or declare it `queue` to handle each reply in order",
                m.name
            ), *span));
    }
    // @ref LLP 1054.000.000 D1 — what a send to this mutation refreshes.
    for (i, (name, span)) in m.refreshes.iter().enumerate() {
        if !c.resources.iter().any(|r| &r.name == name) {
            sink.push(TypeError::new(
                "type-refreshes-not-resource",
                format!("`{name}` is not a resource of this component. To refresh a root resource, declare the mutation in the root and pass the save action to the child."),
                *span,
            ));
        } else if m.refreshes[..i].iter().any(|(n, _)| n == name) {
            sink.push(TypeError::new(
                "type-refreshes-duplicate",
                format!("`{name}` is already named in `refreshes`"),
                *span,
            ));
        }
    }
}

pub(super) fn check_key(
    name: &str,
    key: &Expr,
    expected: &Ty,
    scope: &Scope,
    shapes: &Shapes,
) -> Result<Ty, TypeError> {
    let ty = infer(key, scope, shapes)?;
    if let (Ty::Unknown, Expr::Ident(n, _)) = (&ty, key) {
        if matches!(scope.lookup(n), Some((crate::Ref::Param(_), _))) {
            return crate::err_for_type(
                &ty,
                "type-cannot-infer",
                format!("Cannot infer the type of key `{n}` for `{name}`. Give the action parameter a type or call the action from a handler."),
                key.span(),
            );
        }
    }
    let ty = match ty {
        Ty::Enum(_) => Ty::String,
        ty @ (Ty::String | Ty::Number | Ty::Bool | Ty::Id(..)) => ty,
        other => return crate::err_for_type(&other, "type-send-key", format!("Use a string, number or bool as the key for `{name}`. This expression has type `{other}`."), key.span()),
    };
    if *expected != Ty::Unknown && expected != &ty {
        return err("type-send-key", format!("Use a `{expected}` key for `{name}` here as on its other sends. This key has type `{ty}`."), key.span());
    }
    Ok(ty)
}

pub(super) fn send_key(
    m: &MutationDecl,
    index: usize,
    stmt: &Stmt,
    ct: &mut ComponentTypes,
    scope: &Scope,
    shapes: &Shapes,
) -> Result<(), TypeError> {
    let name = &m.name;
    let expected = ct.send_keys.get(&index);
    if let Some(key) = stmt.send_key() {
        if m.mode != MutationMode::Parallel {
            return err(
                "type-send-key",
                format!("Declare `{name}` as `parallel` or remove `key=` from this send."),
                key.span(),
            );
        }
        let ty = check_key(name, key, expected.unwrap_or(&Ty::Unknown), scope, shapes)?;
        if expected != Some(&ty) {
            std::sync::Arc::make_mut(&mut ct.send_keys).insert(index, ty);
        }
    } else if expected.is_some() {
        return err(
            "type-send-key",
            format!("Supply `key=` on every send to `{name}`."),
            stmt.span(),
        );
    }
    Ok(())
}

pub(super) fn bind_keys(
    c: &Component,
    ct: &mut ComponentTypes,
    names: &crate::calls::Handlers<'_>,
) {
    for (&i, ty) in ct.send_keys.iter() {
        if let Some((name, _)) = &c.mutations[i].failed {
            if let Some(param) = ct.actions[names.actions[name.as_str()]].get_mut(1) {
                *param = ty.clone();
            }
        }
    }
}

pub(super) fn check_handlers(
    c: &Component,
    ct: &ComponentTypes,
    names: &crate::calls::Handlers<'_>,
    sink: &mut Sink,
) {
    for (i, m) in c.mutations.iter().enumerate() {
        let Some((name, _)) = &m.failed else { continue };
        if !ct.send_keys.contains_key(&i) {
            if let Some(param) = c.actions[names.actions[name.as_str()]].params.get(1) {
                sink.push(TypeError::new(
                    "type-send-key",
                    format!(
                        "Use `on failed(e)` or supply `key=` on every parallel send to `{}`.",
                        m.name
                    ),
                    param.span,
                ));
            }
        }
    }
}
