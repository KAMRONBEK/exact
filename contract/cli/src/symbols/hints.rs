//! Authored call sites and action spelling hints for refusals (`LLP 1089`, `LLP 1035.005.000`).

use crate::{CompileError, RelatedLocation};
use contract_syntax::{scope::STATUS_CALLS, Attr, Component, Expr, File, Node, Span, TypeExpr};
use std::cell::OnceCell;
use std::collections::BTreeMap;

pub(crate) fn authored_action_hints<E: Into<CompileError>>(
    file: &File,
    all: Vec<E>,
) -> Vec<CompileError> {
    let mut supplied = BTreeMap::new();
    let expanded = OnceCell::new();
    let mut errors = all
        .into_iter()
        .map(|error| action_hint(file, error.into(), &mut supplied, &expanded))
        .collect::<Vec<_>>();
    // Only the handler establishes that a supplied value needs an action.
    // Its binding can precede the handler in the diagnostic list.
    for error in &mut errors {
        if error.id == "syntax-child-request-state" {
            if let Some(call) = task_call(file, error.span) {
                error.related = Box::new([call]);
            }
        }
        if error.id == "route-shadowed" {
            if let Some(first) = earlier_path(file, error.span) {
                error.related = Box::new([RelatedLocation {
                    span: first.span,
                    file: None,
                    note: format!("Route `{}` declares the same path", first.name),
                }]);
            }
        }
        if matches!(
            error.id.as_str(),
            "type-unknown-name" | "type-unknown-function"
        ) {
            if let Some(candidate) = supplied.get(&error.span) {
                suggest(error, candidate.as_deref());
            }
        }
    }
    errors
}

// The same declaration can be reached through several arms. Name the
// caller only when the task has a single authored call site.
fn task_call(file: &File, span: Span) -> Option<RelatedLocation> {
    let child = file
        .components
        .iter()
        .find(|c| c.tasks.iter().any(|task| task.span == span) && c.supports_frame_tasks(true))?;
    let mut calls = file.components.iter().flat_map(|parent| {
        Node::walk(&parent.view).filter_map(move |node| match node {
            Node::Use { name, span, .. } if name == &child.name => Some(*span),
            _ => None,
        })
    });
    let span = calls.next()?;
    calls.next().is_none().then(|| RelatedLocation {
        span,
        file: None,
        note: format!(
            "To give `{}` a fresh timer each time the arm opens, add `key=\"preview\"` to the call that owns the enclosing state.",
            child.declared_name()
        ),
    })
}

fn earlier_path(file: &File, span: Span) -> Option<&contract_syntax::RouteDecl> {
    let rows = &file.routes.as_ref()?.rows;
    let i = rows.iter().position(|r| r.span == span)?;
    rows[..i]
        .iter()
        .find(|r| !r.notfound && r.pattern == rows[i].pattern)
}

fn suggest(error: &mut CompileError, candidate: Option<&str>) {
    if let Some(at) = error.message.find("; did you mean `") {
        error.message.truncate(at);
    }
    if let Some(candidate) = candidate {
        error
            .message
            .push_str(&format!("; did you mean `{candidate}`?"));
    }
}

// Expansion lifts child declarations into the root. Only the original tree
// can say which action spellings the author can use at a failing handler.
// Walk it on refusal only; successful compilation does no diagnostic work.
fn action_hint(
    file: &File,
    mut error: CompileError,
    supplied_hints: &mut BTreeMap<Span, Option<String>>,
    expanded: &OnceCell<Option<contract_syntax::Expanded>>,
) -> CompileError {
    if file.components.is_empty() {
        return error;
    }
    // An ambiguous call (LLP 1089 D1): the declaration it collides with.
    if error.id == contract_syntax::inline::calls::Ambiguous::ID {
        let found = contract_syntax::inline::calls::ambiguous(file);
        if let Some(a) = found.into_iter().find(|a| a.span == error.span) {
            error.related = Box::new([RelatedLocation {
                span: a.declared,
                file: None,
                note: format!("the {} `{}` is declared here", a.what, a.name),
            }]);
        }
        return error;
    }
    if !matches!(
        error.id.as_str(),
        "type-unknown-name" | "type-unknown-function" | "analyze-unknown-action"
    ) {
        return error;
    }
    let refused = error.message.split('`').nth(1).unwrap_or("").to_owned();
    #[derive(Clone, Copy)]
    struct HintContext<'a> {
        refused: &'a str,
        call: bool,
    }
    let context = HintContext {
        refused: &refused,
        call: error.id == "type-unknown-function",
    };
    /// The action that a handler of an element names, also where a condition turns it off.
    fn action(handler: &Attr) -> &Expr {
        contract_syntax::switched_handler(&handler.name, &handler.value).0
    }
    fn action_type(file: &File, ty: &Option<TypeExpr>) -> bool {
        matches!(ty, Some(TypeExpr::Action(..)))
            || (matches!(ty, Some(TypeExpr::Named(name, _)) if name == "action")
                && !file.shapes.iter().any(|shape| shape.name == "action"))
    }
    fn suggestion<'a>(
        file: &File,
        c: &'a Component,
        name: &str,
        shadowed: &[&str],
        timer: bool,
        call: bool,
    ) -> Option<&'a str> {
        if !name.is_ascii() || !(3..=64).contains(&name.len()) {
            return None;
        }
        let names = c.actions.iter().map(|a| a.name.as_str()).chain(
            c.props
                .iter()
                .chain(&c.injects)
                .filter(|p| !timer && action_type(file, &p.ty))
                .map(|p| p.name.as_str()),
        );
        let mut found = None;
        for candidate in names {
            if shadowed.contains(&candidate)
                || (call
                    && (STATUS_CALLS.contains(&candidate)
                        || candidate == "path"
                        || file.fns.iter().any(|f| f.name == candidate)))
                || !contract_syntax::one_spelling_edit(name.as_bytes(), candidate.as_bytes())
            {
                continue;
            }
            if found.is_some_and(|old| old != candidate) {
                return None;
            }
            found = Some(candidate);
        }
        found
    }
    fn view(
        file: &File,
        c: &Component,
        nodes: &[Node],
        span: Span,
        shadowed: &mut Vec<String>,
        context: HintContext<'_>,
    ) -> Option<(String, Option<String>)> {
        for node in nodes {
            let attrs = match node {
                Node::Element { attrs, .. } => Some((attrs, None)),
                Node::Use { name, args, .. } => file
                    .components
                    .iter()
                    .find(|target| target.name == *name)
                    .map(|target| (args, Some(target))),
                _ => None,
            };
            if let Some((attrs, target)) = attrs {
                for attr in attrs {
                    let is_action = match target {
                        Some(target) => target
                            .props
                            .iter()
                            .any(|p| p.name == attr.name && action_type(file, &p.ty)),
                        None => contract_analyze::HANDLERS.contains(&attr.name.as_str()),
                    };
                    let value = match target {
                        Some(_) => &attr.value,
                        None => action(attr),
                    };
                    if is_action && value.span() == span {
                        if let Expr::Ident(name, _) | Expr::Call(name, _, _) = value {
                            if name != context.refused
                                || c.props.iter().chain(&c.injects).any(|p| p.name == *name)
                            {
                                continue;
                            }
                            let locals: Vec<_> = shadowed.iter().map(String::as_str).collect();
                            return Some((
                                name.clone(),
                                suggestion(file, c, name, &locals, false, context.call)
                                    .map(str::to_owned),
                            ));
                        }
                    }
                }
            }
            let found = match node {
                Node::Element { children, .. } | Node::Use { children, .. } => {
                    view(file, c, children, span, shadowed, context)
                }
                Node::Each {
                    var, index, body, ..
                } => {
                    let names = 1 + index.is_some() as usize;
                    shadowed.push(var.clone());
                    shadowed.extend(index.clone());
                    let found = view(file, c, body, span, shadowed, context);
                    shadowed.truncate(shadowed.len() - names);
                    found
                }
                Node::Match { some, none, .. } => {
                    shadowed.push(some.0.clone());
                    let found = view(file, c, &some.1, span, shadowed, context);
                    shadowed.pop();
                    found.or_else(|| view(file, c, none, span, shadowed, context))
                }
                Node::When {
                    then, otherwise, ..
                } => view(file, c, then, span, shadowed, context)
                    .or_else(|| view(file, c, otherwise, span, shadowed, context)),
                Node::MatchArms { arms, .. } => arms.iter().find_map(|arm| {
                    let prev = shadowed.len();
                    if let contract_syntax::ast::vnext::MatchPattern::Variant { bindings, .. } =
                        &arm.pattern
                    {
                        shadowed.extend(bindings.iter().filter(|b| b.as_str() != "_").cloned());
                    }
                    let found = view(file, c, &arm.body, span, shadowed, context);
                    shadowed.truncate(prev);
                    found
                }),
                Node::Let { name, body, .. } => {
                    shadowed.push(name.clone());
                    let found = view(file, c, body, span, shadowed, context);
                    shadowed.pop();
                    found
                }
                Node::WithStyle { body, .. } | Node::Section { body, .. } => {
                    view(file, c, body, span, shadowed, context)
                }
                Node::Children { .. } | Node::Empty(_) | Node::Slot { .. } | Node::Hole(_) => None,
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }
    // View locals cannot shadow an action in a provider binding.
    fn provided(
        file: &File,
        c: &Component,
        span: Span,
        context: HintContext<'_>,
    ) -> Option<(String, Option<String>)> {
        let b = c.provider_bindings().find(|b| b.expr.span() == span)?;
        (expression_name(&b.expr) == Some(context.refused)).then(|| {
            (
                context.refused.to_owned(),
                suggestion(file, c, context.refused, &[], false, context.call).map(str::to_owned),
            )
        })
    }
    fn expression_name(expr: &Expr) -> Option<&str> {
        match expr {
            Expr::Ident(name, _) | Expr::Call(name, _, _) => Some(name),
            _ => None,
        }
    }
    fn authored_expr(c: &Component, span: Span) -> Option<&Expr> {
        if let Some(b) = c.provider_bindings().find(|b| b.expr.span() == span) {
            return Some(&b.expr);
        }
        let mut found = None;
        Node::walk(&c.view).for_each(|node| {
            let value = match node {
                Node::Element { attrs, .. } => attrs.iter().map(action).find(|v| v.span() == span),
                Node::Use { args, .. } => args.iter().map(|a| &a.value).find(|v| v.span() == span),
                _ => None,
            };
            found = value.or(found);
        });
        found
    }
    fn supplied(
        file: &File,
        instances: &[contract_syntax::Instance],
        parent: u32,
        child: u32,
        name: &str,
        inject: bool,
    ) -> Option<(u32, Span)> {
        let c = file
            .components
            .iter()
            .find(|c| c.name == instances[parent as usize].component)?;
        let use_span = instances[child as usize].span?;
        if !inject {
            return Node::walk(&c.view).find_map(|node| match node {
                Node::Use { args, span, .. } if *span == use_span => args
                    .iter()
                    .find(|a| a.name == name)
                    .map(|a| (parent, a.value.span())),
                _ => None,
            });
        }
        if let Some(b) = c.provides.iter().find(|b| b.name == name) {
            return Some((parent, b.expr.span()));
        }
        // A fill and its receiver share a caller. Find the nearest receiver
        // whose default fill contains this use, then follow its own arguments.
        let (call, binding) = Node::walk(&c.view)
            .filter_map(|node| {
                let Node::Use {
                    name: target,
                    children,
                    span,
                    ..
                } = node
                else {
                    return None;
                };
                let receiver = file.components.iter().find(|c| c.name == *target)?;
                let b = receiver.exposes.iter().find(|b| b.name == name)?;
                children
                    .iter()
                    .any(|child| {
                        !matches!(child, Node::Section { .. })
                            && Node::walk(std::slice::from_ref(child)).any(|n| n.span() == use_span)
                    })
                    .then_some((*span, b.expr.span()))
            })
            .last()?;
        let owner = instances[..child as usize]
            .iter()
            .rposition(|i| i.parent == Some(parent) && i.span == Some(call))?;
        Some((owner as u32, binding))
    }
    fn origin(
        file: &File,
        instances: &[contract_syntax::Instance],
        mut instance: u32,
        mut span: Span,
        refused: &str,
    ) -> Option<(u32, Span)> {
        loop {
            let site = &instances[instance as usize];
            let c = file.components.iter().find(|c| c.name == site.component)?;
            let expr = authored_expr(c, span)?;
            let name = expression_name(expr)?;
            let inject = c.injects.iter().any(|p| p.name == name);
            if name == refused && !inject && !c.props.iter().any(|p| p.name == name) {
                return Some((instance, span));
            }
            if !inject && !c.props.iter().any(|p| p.name == name) {
                return None;
            }
            let mut child = instance;
            loop {
                let site = &instances[child as usize];
                let parent = site.parent?;
                if let Some(source) = supplied(file, instances, parent, child, name, inject) {
                    (instance, span) = source;
                    break;
                }
                if !inject {
                    return None;
                }
                child = parent;
            }
        }
    }
    for c in &file.components {
        let found = if error.id == "analyze-unknown-action" {
            c.tasks
                .iter()
                .find(|task| task.timer.2 == error.span)
                .map(|task| {
                    (
                        task.timer.1.clone(),
                        suggestion(file, c, &task.timer.1, &[], true, false).map(str::to_owned),
                    )
                })
        } else {
            view(file, c, &c.view, error.span, &mut Vec::new(), context)
        };
        if let Some((_name, candidate)) = found {
            // A similarly spelled global function cannot repair an action-valued
            // position. Replace only the old hint, retaining the refusal and span.
            suggest(&mut error, candidate.as_deref());
            return error;
        }
    }
    if error.id != "analyze-unknown-action" {
        if let Some(expanded) = expanded.get_or_init(|| contract_syntax::expand_mapped(file).ok()) {
            let mut sites = Vec::new();
            Node::walk(&expanded.root.view).for_each(|node| {
                if let Node::Element {
                    attrs, instance, ..
                } = node
                {
                    if attrs.iter().any(|a| {
                        contract_analyze::HANDLERS.contains(&a.name.as_str())
                            && action(a).span() == error.span
                            && expression_name(action(a)) == Some(refused.as_str())
                    }) {
                        sites.push(*instance);
                    }
                }
            });
            if !sites.is_empty() {
                // A bare handler can expand to a call with the binding's own span.
                if let Some((_, candidate)) = file
                    .components
                    .iter()
                    .find_map(|c| provided(file, c, error.span, context))
                {
                    supplied_hints.insert(error.span, candidate);
                    return error;
                }
                suggest(&mut error, None);
            }
            let mut resolved = Vec::new();
            for instance in sites {
                let Some((owner, span)) =
                    origin(file, &expanded.instances, instance, error.span, &refused)
                else {
                    return error;
                };
                let c = file
                    .components
                    .iter()
                    .find(|c| c.name == expanded.instances[owner as usize].component)
                    .unwrap();
                let Some((_, Some(candidate))) = provided(file, c, span, context)
                    .or_else(|| view(file, c, &c.view, span, &mut Vec::new(), context))
                else {
                    // A standard function cannot repair a supplied action.
                    supplied_hints.entry(span).or_default();
                    return error;
                };
                resolved.push((span, candidate));
            }
            if let Some((_, candidate)) = resolved.first() {
                if resolved.iter().all(|(_, name)| name == candidate) {
                    suggest(&mut error, Some(candidate));
                    let mut related = error.related.into_vec();
                    for (span, name) in resolved {
                        supplied_hints.insert(span, Some(name));
                        if !related.iter().any(|r| r.span == span) {
                            related.push(RelatedLocation {
                                span,
                                file: None,
                                note: format!("the unknown action `{refused}` is supplied here"),
                            });
                        }
                    }
                    error.related = related.into_boxed_slice();
                }
            }
        }
    }
    error
}
