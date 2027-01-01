//! An app's action or `fn` named like a standard function shadows it, as a JavaScript
//! function declared over a global does. An action `sortBy(key)` therefore shadows
//! standard `sortBy(xs, f, "desc")`; calling it with three arguments must report the
//! action's arity refusal. The root's action shadows nothing in another component, although
//! that component's calls expand into the root, and an owner's action nothing in its store.

use crate::Shapes;
use contract_syntax::{members::declared, Expr, File};
use exact_plan::Stdlib;

/// These calls leave existing page source and write result names available.
pub(crate) fn stdlib_reserves_name(name: &str) -> bool {
    use Stdlib::*;
    !matches!(
        Stdlib::from_name(name),
        None | Some(
            Cbrt | Atan2
                | Exp
                | Log
                | Pow
                | FirstGraphemes
                | CanonicalLocale
                | LangOf
                | Normalize
                | FoldAccents
                | FoldLatinAccents
                | Graphemes
                | IsIdeographic
                | ReplaceCovered
        )
    )
}

/// Each action and `fn` named like a standard function, by (its component,
/// empty for a `fn`; its name). An action prop (`action`, its arity
/// inferred) refuses no call's arguments, so none is listed.
pub(crate) fn declare(file: &File, shapes: &mut Shapes) {
    let actions = file.components.iter().flat_map(|c| {
        c.actions
            .iter()
            .map(|a| (&c.name[..], &a.name, "action", a.span))
    });
    let fns = file.fns.iter().map(|f| ("", &f.name, "`fn`", f.span));
    for (component, name, kind, span) in actions.chain(fns) {
        if Stdlib::from_name(name).is_some() {
            let key = (component.to_string(), name.clone());
            shapes.shadows.entry(key).or_insert((kind, span));
        }
    }
    let calls = file.store_function_calls();
    let standard = calls.filter(|(name, _)| Stdlib::from_name(name).is_some());
    shapes.unbound_calls.extend(standard.map(|(_, span)| span));
    let Some((root, others)) = file.components.split_first() else {
        return;
    };
    for a in (root.actions.iter()).filter(|a| Stdlib::from_name(&a.name).is_some()) {
        let others = (others.iter()).filter(|c| declared(c).all(|(name, ..)| name != a.name));
        for e in crate::routes::component_expressions(others) {
            if let Expr::Call(name, _, span) = e {
                if *name == a.name {
                    shapes.unbound_calls.insert(*span);
                }
            }
        }
    }
}

/// What a refused call of `name` adds when it is the app's `fn`
/// (`component` `None`) or an action of `component` that shadows a standard
/// function: the author most likely meant the standard one. An action the
/// root was expanded with (a child's, `sortBy#1` where the name was taken)
/// is named when one component alone declares it, and otherwise not at all.
pub(crate) fn note(name: &str, component: Option<&str>, shapes: &Shapes) -> String {
    let (base, lifted) = name
        .split_once('#')
        .map_or((name, false), |(base, _)| (base, true));
    let key = |c: &str| (c.to_string(), base.to_string());
    let only = || {
        let mut all = shapes
            .shadows
            .iter()
            .filter(|((c, n), _)| !c.is_empty() && n == base);
        all.next().filter(|_| all.next().is_none()).map(|(_, v)| v)
    };
    let found = match component {
        None => shapes.shadows.get(&key("")),
        Some(c) if !lifted => shapes.shadows.get(&key(c)).or_else(only),
        Some(_) => only(),
    };
    let name = base;
    let Some((kind, at)) = found else {
        return String::new();
    };
    format!(
        "; `{name}` here is your {kind} at line {}, which shadows the standard function `{name}` (`contract vocab {name}`): rename the {kind} to call the standard one",
        at.line
    )
}
