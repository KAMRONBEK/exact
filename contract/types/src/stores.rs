//! The types of a store's members (LLP 1035.005.004 D4): each store is checked whole, where it is
//! declared, and the components that read a member take its type from there.

use crate::prop_defaults::check_default;
use crate::strings::Strings;
use crate::{check_declarations, component, infer, Scope, Sink, Ty, TypeError, Types};
use crate::{Component, ComponentTypes};
use contract_syntax::stores::{action, store_of};
use contract_syntax::{Binding, File, Span, TypeExpr, VisitSpans};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The stores of `file` with the calls of their own actions expanded, and their types.
fn check_members(
    file: &File,
    types: &mut Types,
    sink: &mut Sink,
) -> Vec<(Component, ComponentTypes)> {
    let stores = file.stores();
    if stores.is_empty() {
        return Vec::new();
    }
    let alone = File {
        components: stores.to_vec(),
        shapes: file.shapes.clone(),
        fns: file.fns.clone(),
        ..File::default()
    };
    let (called, refused) = contract_syntax::inline::calls::expand_file(&alone);
    // A call in a cycle is not expanded, and would be refused again as unknown.
    let mut again = Sink::default();
    let cycle = !refused.is_empty();
    for e in refused {
        sink.push(TypeError::new(e.id, e.message, e.span));
    }
    let sink = if cycle { &mut again } else { sink };
    // The root and a route's screen read the router, and either can own the store. Another owner is
    // refused for its copy of the member (`vnext::check_children`).
    let screens = types.shapes.route_components.clone();
    let names = stores.iter().map(|c| c.name.clone());
    types.shapes.route_components.extend(names);
    let mut checked: Vec<Option<(Component, ComponentTypes)>> = vec![None; stores.len()];
    let mut wrong = BTreeSet::new();
    // A store reads the types of those that it injects and has a copy of those that it owns. No
    // store needs itself, so each pass finds one that is ready.
    while let Some(at) = (0..stores.len()).find(|&at| {
        let used = called.components[at].stores.uses();
        checked[at].is_none()
            && (stores.iter().zip(&checked))
                .all(|(s, c)| c.is_some() || !used.clone().any(|name| name == s.name))
    }) {
        let mut c = called.components[at].clone();
        let known = checked.iter().flatten();
        inject_types(&mut c, known.map(|(c, ct)| (c, ct)), types);
        // What is wrong in a store that it uses is reported there.
        let mut caused = Sink::default();
        let blamed = c.stores.uses().any(|name| wrong.contains(name));
        let to = if blamed { &mut caused } else { &mut *sink };
        let before = to.errors.len();
        let ct = component::check_component(&c, types, None, to);
        check_arguments(file, &c, &types.component_scope(&c, &ct), types, to);
        let mut found = to.errors.split_off(before);
        caused_by_arguments(file, std::iter::once(&c), &mut found);
        to.errors.extend(found);
        if blamed || to.errors.len() > before {
            wrong.insert(c.name.clone());
        }
        checked[at] = Some((c, ct));
    }
    types.shapes.route_components = screens;
    checked.into_iter().flatten().collect()
}

/// Give `c` the types of the members that it reads of the stores that it injects.
fn inject_types<'a>(
    c: &mut Component,
    stores: impl Iterator<Item = (&'a Component, &'a ComponentTypes)> + Clone,
    types: &Types,
) {
    for injected in &c.stores.injected {
        let Some((store, ct)) = stores.clone().find(|(s, _)| s.name == injected.store) else {
            continue;
        };
        let scope = types.component_scope(store, ct);
        for read in &injected.reads {
            let name = read.name(&injected.alias);
            let Some(param) = c.injects.iter_mut().find(|p| p.name == name) else {
                continue;
            };
            let span = injected.span;
            let ty = if let Some(action) = action(store, read) {
                let at = store.actions.iter().position(|a| a.name == action.name);
                let params = at.and_then(|i| ct.actions.get(i)).into_iter().flatten();
                // A parameter that the store leaves open takes any value.
                let params = params.map(|ty| written(ty, span)).collect();
                Some(TypeExpr::Action(params, span))
            } else {
                infer(&read.value("", span), &scope, &types.shapes)
                    .ok()
                    .and_then(|ty| written(&ty, span))
            };
            if let Some(ty) = ty {
                param.ty = Some(ty);
            }
        }
    }
}

/// A file that declares stores and no component, with a root that shows nothing: an editor can
/// open one, and its stores are checked beside that root.
pub fn beside_a_root(file: &File) -> Option<File> {
    if !file.components.is_empty() || file.stores().is_empty() {
        return None;
    }
    let root = contract_syntax::parse("component App:\n  view:\n    text \"\"\n");
    let mut shown = file.clone();
    shown.components = root.expect("the root is well formed").components;
    Some(shown)
}

/// Give each component the types of the members that it reads of an injected store.
pub fn type_injects(file: &mut File) {
    let mut all = file.components.iter().chain(file.stores());
    if all.all(|c| c.stores.injected.is_empty()) {
        return;
    }
    // [`check`] reports what is wrong with a declaration or a store, and checks each `t(…)`
    // against the tables, which are not read yet.
    let Ok(shapes) = check_declarations(file, Some(Arc::new(Strings::default()))) else {
        return;
    };
    let mut types = Types {
        shapes,
        ..Types::default()
    };
    let stores = check_members(file, &mut types, &mut Sink::default());
    file.with_stores(|file| {
        for c in &mut file.components {
            inject_types(c, stores.iter().map(|(c, ct)| (c, ct)), &types);
        }
    });
}

/// Check every member of every store, whether or not a component reads it, and return
/// `file.stores()` with their calls expanded, and the types of each. [`crate::refinements`] checks
/// each `where` with them, and `contract-analyze` the sends.
pub(crate) fn check(
    file: &File,
    types: &mut Types,
    sink: &mut Sink,
) -> Option<Vec<(Component, ComponentTypes)>> {
    let before = sink.errors.len();
    let stores = check_members(file, types, sink);
    for (store, ct) in &stores {
        for p in &store.persist {
            let slot = store.states.iter().position(|s| s.name == p.name);
            if let Some(t) = slot.and_then(|i| ct.slots.get(i)) {
                crate::persist::check_type(p, t, &types.shapes, sink);
            }
        }
        for (p, want) in store.props.iter().zip(&ct.props) {
            if let Some(default) = file.prop_default(&store.name, &p.name) {
                sink.keep_unit(check_default(types, store, &p.name, want, default, false));
            }
        }
    }
    if sink.errors.len() > before {
        return None;
    }
    for c in file.components.iter().chain(file.stores()) {
        for injected in &c.stores.injected {
            let Some((store, ct)) = stores.iter().find(|(s, _)| s.name == injected.store) else {
                continue;
            };
            for read in &injected.reads {
                let name = read.name(&injected.alias);
                let open = (c.injects.iter())
                    .any(|p| p.name == name && matches!(p.ty, Some(TypeExpr::Infer(_))));
                if open {
                    let scope = types.component_scope(store, ct);
                    // `operation(…)` of a mutation without `keep` has no value at all.
                    if let Err(e) = infer(&read.value("", injected.span), &scope, &types.shapes) {
                        sink.push(e);
                        continue;
                    }
                    sink.push(TypeError::new(
                        "type-cannot-infer",
                        format!(
                            "cannot infer the type of `{}.{}` from the store: declare it there",
                            injected.alias, read.member
                        ),
                        injected.span,
                    ));
                }
            }
        }
    }
    (sink.errors.len() == before).then_some(stores)
}

/// Check the arguments of the `store` lines that `c` wrote against the parameters of each store.
pub(crate) fn check_arguments(
    file: &File,
    c: &Component,
    scope: &Scope,
    types: &Types,
    sink: &mut Sink,
) {
    for used in c.stores.written() {
        check_call(file, used, scope, types, sink);
    }
}

pub(crate) fn check_call(
    file: &File,
    used: &contract_syntax::stores::StoreUse,
    scope: &Scope,
    types: &Types,
    sink: &mut Sink,
) {
    let Some(store) = file.stores().iter().find(|s| s.name == used.store) else {
        return;
    };
    for (arg, param) in used.args.iter().zip(&store.props) {
        // The check of the store refuses a parameter whose type is unknown.
        let Some(Ok(want)) = param.ty.as_ref().map(|ty| types.shapes.resolve(ty)) else {
            continue;
        };
        let got = sink.keep(infer(arg, scope, &types.shapes));
        if !crate::checks::accepts_expr(&want, arg, &got, scope, &types.shapes) {
            sink.push(TypeError::new(
                ARGUMENT,
                format!(
                    "`{}` of the store `{}` is `{want}`, and this passes `{got}`",
                    param.name,
                    store.declared_name()
                ),
                arg.span(),
            ));
        }
    }
}

/// Leave out the errors that an argument of the wrong type causes in the members of its store,
/// which were checked without it, and where that store is provided.
pub(crate) fn caused_by_arguments<'a>(
    file: &File,
    owners: impl Iterator<Item = &'a Component> + Clone,
    errors: &mut Vec<TypeError>,
) {
    let refused: Vec<Span> = (errors.iter())
        .filter(|e| e.id == ARGUMENT)
        .map(|e| e.span)
        .collect();
    let lines = owners.clone().flat_map(|c| &c.stores.lifted);
    let wrong: BTreeSet<&str> = lines
        .filter(|used| used.args.iter().any(|arg| refused.contains(&arg.span())))
        .map(|used| used.store.as_str())
        .collect();
    if wrong.is_empty() {
        return;
    }
    let mut caused = BTreeSet::new();
    for c in owners {
        let is_wrong = |b: &&Binding| store_of(&b.expr).is_some_and(|s| wrong.contains(s));
        let aliases: Vec<_> = c.provider_bindings().filter(is_wrong).collect();
        let of_wrong = |b: &&Binding| {
            let alias = b.name.split_once('.').map(|(alias, _)| alias);
            alias.is_some_and(|alias| aliases.iter().any(|b| b.name == alias))
        };
        caused.extend(c.provider_bindings().filter(of_wrong).map(|b| b.span));
    }
    for store in file.stores().iter().filter(|s| wrong.contains(&*s.name)) {
        store.clone().visit_spans(&mut |span| {
            caused.insert(*span);
        });
    }
    errors.retain(|e| e.id == ARGUMENT || !caused.contains(&e.span));
}

pub(crate) const ARGUMENT: &str = "type-store-argument";

/// How an author writes `ty`, where there is a way to.
pub fn written(ty: &Ty, span: Span) -> Option<TypeExpr> {
    match ty {
        Ty::Number => Some(TypeExpr::Named("number".into(), span)),
        Ty::String => Some(TypeExpr::Named("string".into(), span)),
        Ty::Bool => Some(TypeExpr::Named("bool".into(), span)),
        Ty::Unit => Some(TypeExpr::Named("unit".into(), span)),
        Ty::Record(name) | Ty::TaggedEnum(name) => Some(TypeExpr::Named(name.clone(), span)),
        Ty::List(inner) => Some(TypeExpr::List(Box::new(written(inner, span)?), span)),
        Ty::BoundedList(inner, bound) => Some(TypeExpr::BoundedList(
            Box::new(written(inner, span)?),
            std::num::NonZeroU32::new(*bound)?,
            span,
        )),
        Ty::Option(inner) => Some(TypeExpr::Option(Box::new(written(inner, span)?), span)),
        Ty::Enum(values) => Some(TypeExpr::Enum(values.clone(), span)),
        Ty::Id(name, carrier) => Some(TypeExpr::Id(name.clone(), *carrier, span)),
        _ => None,
    }
}
