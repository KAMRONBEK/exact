//! A mutation's declaration: what it refreshes, and what its handlers receive.

use super::{err, infer, ComponentTypes, Scope, Shapes, Sink, Ty, TypeError};
use contract_syntax::{Component, Expr, MutationDecl, MutationMode, Stmt};

/// Check mutation `m` of `c`.
pub(crate) fn check(c: &Component, m: &MutationDecl, child: bool, sink: &mut Sink) {
    if let Some(keep) = &m.keep {
        if keep.ms <= 0.0 || keep.ms > 30.0 * 86_400_000.0 {
            sink.push(TypeError::new(
                "type-keep-duration",
                "Use a positive `keep` duration of at most 30d.".into(),
                keep.span,
            ));
        }
        if m.mode == MutationMode::Parallel {
            sink.push(TypeError::new(
                "type-keep-parallel",
                "Remove `parallel` from a kept mutation; use `queue` for ordered sends.".into(),
                keep.span,
            ));
        }
        if let Some(close) = &m.closes {
            if close.ms <= keep.ms {
                sink.push(TypeError::new(
                    "type-closes-duration",
                    "Make `within` longer than `keep`.".into(),
                    close.span,
                ));
            }
        }
    }
    // @ref LLP 1172.013 E11 — the slot shows only the latest of a parallel
    // mutation's replies, so its `then` action takes each one.
    if let (MutationMode::Parallel, Some((then, span))) = (m.mode, &m.then) {
        let action = c.actions.iter().find(|a| &a.name == then);
        if action.is_some_and(|a| !(1..=2).contains(&a.params.len())) {
            let shown = contract_syntax::inline::calls::shown(then);
            sink.push(TypeError::new("type-parallel-then", format!(
                "`{}` is `parallel`, so it can skip a reply that another overtakes. Declare `action {shown}(reply)` to run once with each reply, or `action {shown}(reply, key)` when each send has `key=`",
                m.name
            ), *span));
        }
    }
    // @ref LLP 1054.000.000 D1 — what a send to this mutation refreshes.
    for (i, (name, span)) in m.refreshes.iter().enumerate() {
        // Expansion resolves child inputs at each use. The expanded root
        // must name only resources, including after two aliases resolve.
        let input = child && c.props.iter().chain(&c.injects).any(|p| &p.name == name);
        if !input && !c.resources.iter().any(|r| &r.name == name) {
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
        if m.keep.is_some() {
            return err(
                "type-keep-key",
                "Remove `key=` from a send to a kept mutation.",
                key.span(),
            );
        }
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

/// Give the `then` action that takes a reply the type of that reply.
pub(super) fn bind_replies(
    c: &Component,
    ct: &mut ComponentTypes,
    names: &crate::calls::Handlers<'_>,
) {
    for (i, action) in receivers(c, names) {
        if let Some(param @ Ty::Unknown) = ct.actions[action].get_mut(0) {
            *param = ct.mutations[i].clone();
        }
    }
}

/// Each mutation whose `then` action has a parameter, with that action.
fn receivers<'a>(
    c: &'a Component,
    names: &'a crate::calls::Handlers<'_>,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    c.mutations.iter().enumerate().filter_map(|(i, m)| {
        let (then, _) = m.then.as_ref()?;
        let action = *names.actions.get(then.as_str())?;
        (!c.actions[action].params.is_empty()).then_some((i, action))
    })
}

pub(super) fn bind_keys(
    c: &Component,
    ct: &mut ComponentTypes,
    names: &crate::calls::Handlers<'_>,
) {
    let failed = c.mutations.iter().enumerate().filter_map(|(i, m)| {
        let (name, _) = m.failed.as_ref()?;
        Some((i, *names.actions.get(name.as_str())?))
    });
    for (i, action) in failed.chain(receivers(c, names)) {
        let (Some(ty), Some(None)) = (
            ct.send_keys.get(&i),
            c.actions[action].params.get(1).map(|p| p.ty.as_ref()),
        ) else {
            continue;
        };
        ct.actions[action][1] = ty.clone();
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
        let Some(&action) = names.actions.get(name.as_str()) else {
            continue;
        };
        if !ct.send_keys.contains_key(&i) {
            if let Some(param) = c.actions[action].params.get(1) {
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
    // The analyzer checks the action of any other mutation, which takes the reply alone.
    let parallel = |(i, _): &(usize, usize)| c.mutations[*i].mode == MutationMode::Parallel;
    for (i, action) in receivers(c, names).filter(parallel) {
        let name = &c.mutations[i].name;
        let params = &c.actions[action].params;
        let types = &ct.actions[action];
        let (reply, found) = (&ct.mutations[i], &types[0]);
        if found != reply {
            sink.push(TypeError::new(
                "type-parallel-then",
                format!("`{}` receives each reply to `{name}`, of type `{reply}`. This parameter has type `{found}`.", params[0].name),
                params[0].span,
            ));
        }
        let Some(param) = params.get(1) else { continue };
        match ct.send_keys.get(&i) {
            None => sink.push(TypeError::new(
                "type-send-key",
                format!("Remove `{}` or supply `key=` on every send to `{name}`.", param.name),
                param.span,
            )),
            Some(key) if key != &types[1] => sink.push(TypeError::new(
                "type-send-key",
                format!("`{}` receives the key of each send to `{name}`, of type `{key}`. This parameter has type `{}`.", param.name, types[1]),
                param.span,
            )),
            Some(_) => {}
        }
    }
}

/// Check a kept mutation's account in the settled component scope.
pub(super) fn check_owners(c: &Component, scope: &Scope, shapes: &Shapes, sink: &mut Sink) {
    for owner in c
        .mutations
        .iter()
        .filter_map(|m| m.keep.as_ref()?.owner.as_ref())
    {
        match infer(owner, scope, shapes) {
            Ok(Ty::String) => {}
            Ok(Ty::Option(t)) if matches!(*t, Ty::String | Ty::Unknown) => {}
            Ok(_) => sink.push(TypeError::new(
                "type-keep-owner",
                "Use a string or an option of a string after `for`.".into(),
                owner.span(),
            )),
            Err(e) => sink.push(e),
        }
    }
}

/// A request with an operation marker belongs only to a kept send or its closing source.
pub(super) fn check_file(file: &contract_syntax::File, shapes: &Shapes) -> Result<(), TypeError> {
    use contract_syntax::{SourceDecl, SourceWord, Span};
    let bad = |id, message: &str, span| TypeError::new(id, message.into(), span);
    let marker = SourceDecl::uses_operation;
    let http = |s: &SourceDecl| {
        s.profile == contract_syntax::SourceProfile::Shape
            && s.lines.iter().filter(|l| l.key == "graphql").all(|l| l.words.iter().any(|w| {
                matches!(w, SourceWord::Quoted(t) if exact_plan::launch_set::is_mutation_graphql_document(t))
            }))
            && !s.is_socket()
            && s.socket_target().is_none()
            && !s
                .lines
                .iter()
                .any(|l| matches!(l.key.as_str(), "live" | "next"))
    };
    let picked = |s: &SourceDecl| {
        s.params.iter().any(|p| {
            fn contains(t: &Ty, shapes: &Shapes, seen: &mut Vec<String>) -> bool {
                match t {
                    Ty::Record(n) if n == "Picked" => true,
                    Ty::Option(t) | Ty::List(t) | Ty::BoundedList(t, _) => {
                        contains(t, shapes, seen)
                    }
                    Ty::TaggedEnum(n) if !seen.contains(n) => {
                        seen.push(n.clone());
                        shapes.tagged_enums.get(n).is_some_and(|variants| {
                            variants
                                .iter()
                                .flat_map(|(_, fields)| fields)
                                .any(|(_, t)| contains(t, shapes, seen))
                        })
                    }
                    Ty::Record(n) if !seen.contains(n) => {
                        seen.push(n.clone());
                        shapes
                            .map
                            .get(n)
                            .is_some_and(|fs| fs.iter().any(|(_, t)| contains(t, shapes, seen)))
                    }
                    _ => false,
                }
            }
            p.ty.as_ref()
                .and_then(|t| shapes.resolve(t).ok())
                .is_some_and(|t| contains(&t, shapes, &mut Vec::new()))
        })
    };
    let other_use = |name: &str, span| {
        if file.sources.iter().any(|s| s.name == name && marker(s)) {
            Err(bad("type-operation-use", "Use a source without `{operation}` here. An operation marker belongs only to a kept `send` or a closing source.", span))
        } else {
            Ok(())
        }
    };
    for close in file.collections().iter().filter_map(|c| c.served.as_ref()) {
        other_use(&close.source, close.span)?;
    }
    for row in file.routes.iter().flat_map(|r| &r.rows) {
        for field in &row.fields {
            if field.name == "pages" {
                if let Expr::Call(source, _, span) = &field.value {
                    other_use(source, *span)?;
                }
            }
        }
    }
    let root = file.authored_root().span;
    let components = file.components.iter().map(|c| (c, c.span == root));
    // The root can own a store, so what only the root may hold can stand in one.
    let unowned = file.unowned_stores().map(|(_, store)| (store, true));
    for (c, in_root) in components.chain(unowned) {
        for m in &c.mutations {
            let Some(keep) = &m.keep else {
                if let Some(close) = &m.closes {
                    return Err(bad(
                        "type-closes-keep",
                        "Add `keep` to this mutation or remove `closes`.",
                        close.span,
                    ));
                }
                continue;
            };
            if !in_root {
                let message = match m.name.contains('.') {
                    true => format!("`{}` is kept, which only a mutation of the root component can be.", m.name),
                    false => "Move this kept mutation to the root component and pass its action to the child.".into(),
                };
                return Err(bad(
                    "type-keep-root",
                    &file.misplaced(c, &m.name, message, ""),
                    keep.span,
                ));
            }
            if let Some(close) = &m.closes {
                let s = file.sources.iter().find(|s| s.name == close.source);
                let expected = Ty::Option(Box::new(shapes.resolve(&m.shape)?));
                let valid = s.is_some_and(|s| {
                    let graphql = s.lines.iter().find(|l| l.key == "graphql");
                    let writes = graphql.map_or_else(|| s.lines.iter().any(|l| l.key == "method" && l.words.iter().any(|w| {
                        matches!(w, SourceWord::Bare(t) | SourceWord::Quoted(t) if !matches!(t.as_str(), "GET" | "HEAD" | "OPTIONS"))
                    })), |l| l.words.iter().any(|w| {
                        matches!(w, SourceWord::Quoted(t) if exact_plan::launch_set::is_mutation_graphql_document(t))
                    }));
                    http(s) && !s.lines.iter().any(|l| l.key == "readonly") && !picked(s) && marker(s) && s.params.is_empty() && writes
                        && shapes.resolve(&s.shape).ok().as_ref() == Some(&expected)
                });
                if !valid {
                    return Err(bad("type-keep-closes", "Name a declared HTTP closing source with no parameters, `{operation}`, a write method and an option of this mutation's shape.", close.span));
                }
            }
        }
        for r in &c.resources {
            for (name, at) in std::iter::once((&r.source, r.span))
                .chain(r.placeholder.iter().map(|p| (&p.source, p.span)))
            {
                if file.sources.iter().any(|s| &s.name == name && marker(s)) {
                    return Err(bad(
                        "type-operation-resource",
                        "Use a source without `{operation}` for a resource or its `else`.",
                        at,
                    ));
                }
            }
        }
        fn sends<'a>(body: &'a [Stmt], out: &mut Vec<(&'a str, &'a str, Span)>) {
            for stmt in body {
                match stmt {
                    Stmt::Command { name, span, .. } => out.push(("", name, *span)),
                    Stmt::Send {
                        target,
                        source,
                        span,
                        ..
                    } => out.push((target, source, *span)),
                    Stmt::If {
                        then, otherwise, ..
                    } => {
                        sends(then, out);
                        sends(otherwise, out);
                    }
                    Stmt::Match { some, none, .. } => {
                        sends(&some.1, out);
                        sends(none, out);
                    }
                    Stmt::MatchArms { arms, .. } => {
                        for a in arms {
                            sends(&a.body, out);
                        }
                    }
                    Stmt::Call { body, .. } => sends(body, out),
                    _ => {}
                }
            }
        }
        let mut calls = Vec::new();
        for a in &c.actions {
            sends(&a.body, &mut calls);
        }
        for (target, source, at) in calls {
            if target.is_empty() {
                other_use(source, at)?;
                continue;
            }
            let kept = c
                .mutations
                .iter()
                .find(|m| m.name == target)
                .is_some_and(|m| m.keep.is_some());
            let decl = file.sources.iter().find(|s| s.name == source);
            if kept {
                let Some(s) = decl.filter(|s| http(s) && !picked(s)) else {
                    return Err(bad("type-keep-source", "Send a kept mutation to a declared HTTP source without picked files or streaming.", at));
                };
                if !marker(s) {
                    return Err(bad(
                        "type-keep-operation",
                        "Use a source without a parameter named `operation`, with `{operation}` in its address or a header for this kept send.",
                        at,
                    ));
                }
            } else if decl.is_some_and(marker) {
                return Err(bad(
                    "type-operation-send",
                    "Add `keep` to the mutation or use a source without `{operation}`.",
                    at,
                ));
            }
        }
    }
    Ok(())
}
