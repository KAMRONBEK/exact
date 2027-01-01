//! The parameters of a component's action props, declared or found from its uses.

use crate::components::component_inputs;
use crate::components_frames::{
    collect_expr_idents, collect_stmt_idents, direct_use_targets, split_action_arg,
};
use contract_syntax::{Component, Expanded, Expr, Node};
use contract_types::{ComponentTypes, Ref, Scope, Ty, Types};
use std::collections::{BTreeMap, BTreeSet};

/// The parameters that a body supplies to each of its bare `action` props.
pub(crate) type Signatures<'a> = BTreeMap<&'a str, Vec<Ty>>;

/// The parameters of an action prop. A bare `action` that takes any has them written into the
/// types that lowering reads (`Prepared::types`).
pub(crate) fn action_prop_params(ty: &Ty) -> Option<&[Ty]> {
    match ty {
        Ty::Action(Some(params)) => Some(params),
        Ty::Action(None) => Some(&[]),
        _ => None,
    }
}

/// Give each bare `action` prop the parameters that its body supplies, as if the declaration
/// had written them.
pub(crate) fn with_signatures(
    file: &contract_syntax::File,
    types: &Types,
    mut projected: Option<Types>,
    untyped: &BTreeMap<&str, Signatures<'_>>,
) -> Option<Types> {
    for (ci, c) in file.components.iter().enumerate() {
        let Some(signatures) = untyped.get(c.name.as_str()) else {
            continue;
        };
        for (pi, p) in component_inputs(c).enumerate() {
            if let Some(params) = signatures.get(p.name.as_str()).filter(|p| !p.is_empty()) {
                let types = projected.get_or_insert_with(|| types.clone());
                types.components[ci].props[pi] = Ty::Action(Some(params.clone()));
            }
        }
    }
    projected
}

/// What each component with bare `action` props supplies to them, or `None` when that is not
/// one known signature for each prop. Only the handlers of a component in `tied` tell it.
pub(crate) type AllSignatures<'a> = BTreeMap<&'a str, Option<Signatures<'a>>>;

/// Leave a prop open for expansion when a slot exposes the name passed to it.
fn slot_arguments(file: &contract_syntax::File) -> BTreeSet<(&str, &str)> {
    let exposes: BTreeMap<_, _> = file
        .components
        .iter()
        .filter(|c| !c.exposes.is_empty())
        .map(|c| (c.name.as_str(), &c.exposes))
        .collect();
    let mut open = BTreeSet::new();
    if exposes.is_empty() {
        return open;
    }
    for node in file.components.iter().flat_map(|c| Node::walk(&c.view)) {
        let Node::Use { name, children, .. } = node else {
            continue;
        };
        let Some(names) = exposes.get(name.as_str()) else {
            continue;
        };
        let default = children
            .iter()
            .filter(|n| !matches!(n, Node::Section { .. }));
        for child in default.flat_map(|n| Node::walk(std::slice::from_ref(n))) {
            let Node::Use { name, args, .. } = child else {
                continue;
            };
            for arg in args {
                if let Expr::Ident(id, _) = &arg.value {
                    if names.iter().any(|b| b.name == *id) {
                        open.insert((name.as_str(), arg.name.as_str()));
                    }
                }
            }
        }
    }
    open
}

#[derive(Clone, Copy, PartialEq)]
enum Purpose {
    Share,
    Annotate,
}

/// A handler can supply an optional event record. Only its callers can tell
/// whether a bare action takes that record. Keep conflicting or incomplete
/// bindings bare so lowering can decide which uses to share (LLP 1243.002).
fn caller_signatures(
    file: &contract_syntax::File,
    types: &Types,
    expanded: &Expanded,
    tied: &BTreeSet<&str>,
    all: &AllSignatures<'_>,
    purpose: Purpose,
) -> BTreeMap<(usize, usize), Vec<Ty>> {
    let open = slot_arguments(file);
    let mut targets = BTreeMap::new();
    for (ci, c) in file.components.iter().enumerate() {
        let Some(Some(uses)) = all.get(c.name.as_str()) else {
            continue;
        };
        if tied.contains(c.name.as_str()) {
            continue;
        }
        for (pi, prop) in c.props.iter().enumerate() {
            if matches!(types.components[ci].props[pi], Ty::Action(None))
                && uses.contains_key(prop.name.as_str())
                && !open.contains(&(c.name.as_str(), prop.name.as_str()))
            {
                targets
                    .entry(c.name.as_str())
                    .or_insert_with(Vec::new)
                    .push((ci, pi, prop.name.as_str()));
            }
        }
    }
    if targets.is_empty() {
        return BTreeMap::new();
    }

    // Resolve names once, while the caller's lexical bindings are in scope.
    let mut bindings = BTreeMap::new();
    let mut forwarded = BTreeSet::new();
    for (ci, c) in file.components.iter().enumerate() {
        let caller = if ci == 0 { &expanded.root } else { c };
        let scope = types.component_scope(caller, &types.components[ci]);
        contract_types::visit_scoped(&c.view, &scope, &types.shapes, &mut |node, scope| {
            let Node::Use { name, args, .. } = node else {
                return;
            };
            let Some(props) = targets.get(name.as_str()) else {
                return;
            };
            for &(target, pi, prop) in props {
                let arg = args.iter().find(|a| a.name == prop);
                let binding = arg.and_then(|a| {
                    let (id, bound) = match &a.value {
                        Expr::Ident(id, _) => (id.as_str(), 0),
                        Expr::Call(id, args, _) if purpose == Purpose::Annotate => {
                            (id.as_str(), args.len())
                        }
                        _ => return None,
                    };
                    let (reference, ty) = scope.lookup(id)?;
                    if let (Ref::Prop(i), Ty::Action(None)) = (reference, ty) {
                        forwarded.insert((ci, i as usize));
                        forwarded.insert((target, pi));
                    }
                    Some((ci, reference, bound))
                });
                bindings
                    .entry((target, pi))
                    .or_insert_with(Vec::new)
                    .push(binding);
            }
        });
    }

    // Standalone handlers keep the callee-side checks in bare_signature.
    if purpose == Purpose::Share {
        bindings.retain(|key, _| forwarded.contains(key));
    }

    // Each successful round resolves at least one prop. Cycles without a
    // complete signature stop when no remaining binding can be resolved.
    let mut resolved = BTreeMap::new();
    loop {
        let before = bindings.len();
        bindings.retain(|&(target, pi), sources| {
            let params = |source: &Option<(usize, Ref, usize)>| {
                let (ci, reference, bound) = (*source)?;
                let caller = &types.components[ci];
                let full = match reference {
                    Ref::Action(i) => Some(&caller.actions[i as usize]),
                    Ref::Prop(i) => match &caller.props[i as usize] {
                        Ty::Action(Some(params)) => Some(params),
                        Ty::Action(None) => resolved.get(&(ci, i as usize)),
                        _ => None,
                    },
                    _ => None,
                }?;
                full.get(bound..)
            };
            let Some(first) = params(&sources[0]) else {
                return true;
            };
            if !first.iter().all(Ty::is_complete)
                || sources.iter().skip(1).any(|s| params(s) != Some(first))
            {
                return true;
            }
            resolved.insert((target, pi), first.to_vec());
            false
        });
        if bindings.len() == before {
            break;
        }
    }
    resolved
}

/// Bare props with a known use and one complete remaining signature across callers.
/// The editor checks the resulting declarations together before offering the edit.
pub fn action_annotations(
    file: &contract_syntax::File,
    types: &Types,
    expanded: &Expanded,
) -> Vec<(contract_syntax::Span, String)> {
    let tied = BTreeSet::new();
    let all = body_signatures(file, types, &tied, Purpose::Annotate);
    let resolved = caller_signatures(file, types, expanded, &tied, &all, Purpose::Annotate);
    let mut edits = Vec::new();
    for ((ci, pi), params) in resolved {
        let prop = &file.components[ci].props[pi];
        if let Some(contract_syntax::TypeExpr::Action(None, span)) = prop.ty.as_ref() {
            let ty = types.shapes.as_named_at(&Ty::Action(Some(params)), *span);
            edits.push((*span, ty.to_string()));
        }
    }
    edits
}

pub(crate) fn bare_signatures<'a>(
    file: &'a contract_syntax::File,
    types: &Types,
    expanded: &Expanded,
    tied: &BTreeSet<&str>,
) -> AllSignatures<'a> {
    let mut all = body_signatures(file, types, tied, Purpose::Share);
    if !all.is_empty() {
        let resolved = caller_signatures(file, types, expanded, tied, &all, Purpose::Share);
        for ((ci, pi), params) in resolved {
            let c = &file.components[ci];
            if let Some(Some(props)) = all.get_mut(c.name.as_str()) {
                props.insert(&c.props[pi].name, params);
            }
        }
    }
    all
}

fn body_signatures<'a>(
    file: &'a contract_syntax::File,
    types: &Types,
    tied: &BTreeSet<&str>,
    purpose: Purpose,
) -> AllSignatures<'a> {
    let mut all = AllSignatures::new();
    let bare = |ct: &ComponentTypes| ct.props.iter().any(|ty| matches!(ty, Ty::Action(None)));
    if types.components.iter().any(bare) {
        let components = file.components.iter().zip(&types.components);
        let by_name = components.map(|(c, ct)| (c.name.as_str(), (c, ct)));
        let by_name = by_name.collect();
        for c in &file.components {
            bare_signature(&c.name, &by_name, types, tied, &mut all, purpose);
        }
    }
    all
}

/// What `name` supplies to each of its bare `action` props: the arguments of a handler, then
/// the event's payload, the arguments of a statement, or what the component that it passes the
/// prop on to supplies. No signature is known when two of them differ, a type is not known, or
/// the prop is read anywhere else.
fn bare_signature<'a>(
    name: &str,
    by_name: &BTreeMap<&'a str, (&'a Component, &ComponentTypes)>,
    types: &Types,
    tied: &BTreeSet<&str>,
    all: &mut AllSignatures<'a>,
    purpose: Purpose,
) {
    let Some((&name, &(c, ct))) = by_name.get_key_value(name) else {
        return;
    };
    let bare: BTreeSet<&str> = component_inputs(c)
        .zip(&ct.props)
        .filter(|(_, ty)| matches!(ty, Ty::Action(None)))
        .map(|(p, _)| p.name.as_str())
        .collect();
    // A component that calls itself finds no signature here.
    if bare.is_empty() || all.contains_key(name) {
        return;
    }
    all.insert(name, None);
    for child in direct_use_targets(c) {
        bare_signature(child, by_name, types, tied, all, purpose);
    }
    let tied = tied.contains(name);
    let mut found = Signatures::new();
    let mut agree = true;
    let mut supply = |name: &'a str, params: Option<Vec<Ty>>| {
        agree &= params
            .is_some_and(|params| *found.entry(name).or_insert_with(|| params.clone()) == params);
    };
    let mut reads = BTreeSet::new();
    for s in &c.states {
        collect_expr_idents(&s.expr, &mut reads);
    }
    for d in &c.derives {
        collect_expr_idents(&d.expr, &mut reads);
    }
    let scope = types.component_scope(c, ct);
    for (a, params) in c.actions.iter().zip(&ct.actions) {
        collect_stmt_idents(&a.body, &mut reads);
        let params = a.params.iter().zip(params).enumerate();
        let mut inner = scope.clone();
        inner.push(
            params
                .map(|(i, (p, ty))| (p.name.clone(), Ref::Param(i as u32), ty.clone()))
                .collect(),
        );
        let shapes = &types.shapes;
        contract_types::visit_commands(&a.body, &inner, shapes, &mut |name, args, scope| {
            if bare.contains(name) {
                let known = args.is_empty() || !tied;
                supply(name, argument_types(args, scope, types).filter(|_| known));
            }
        });
    }
    contract_types::visit_scoped(&c.view, &scope, &types.shapes, &mut |node, scope| {
        let (tag, positional, attrs) = match node {
            Node::Element {
                tag,
                positional,
                attrs,
                ..
            } => (tag, positional, attrs),
            Node::Use { name, args, .. } => {
                for a in args {
                    let passed = split_action_arg(&a.value).filter(|(name, _)| bare.contains(name));
                    let Some((prop, bound)) = passed else {
                        collect_expr_idents(&a.value, &mut reads);
                        continue;
                    };
                    bound
                        .iter()
                        .for_each(|e| collect_expr_idents(e, &mut reads));
                    let rest = by_name.get(name.as_str()).and_then(|(child, types)| {
                        let mut inputs = component_inputs(child).zip(&types.props);
                        match inputs.find(|(p, _)| p.name == a.name)?.1 {
                            Ty::Action(None) => {
                                all.get(name.as_str())?.as_ref()?.get(a.name.as_str())
                            }
                            Ty::Action(params) => params.as_ref(),
                            _ => None,
                        }
                    });
                    let params = argument_types(bound, scope, types).zip(rest);
                    let params = params.map(|(bound, rest)| [&bound[..], rest].concat());
                    supply(prop, params.filter(|_| !tied));
                }
                return;
            }
            _ => {
                for e in node.exprs() {
                    collect_expr_idents(e, &mut reads);
                }
                return;
            }
        };
        for e in positional {
            collect_expr_idents(e, &mut reads);
        }
        for a in attrs {
            let (action, switch) = contract_syntax::switched_handler(&a.name, &a.value);
            let called = split_action_arg(action)
                .filter(|(name, _)| bare.contains(name) && types.shapes.is_host_handler(tag, a));
            let Some((name, args)) = called else {
                collect_expr_idents(&a.value, &mut reads);
                continue;
            };
            for value in args.iter().chain(switch.map(|s| s.condition)) {
                collect_expr_idents(value, &mut reads);
            }
            let control = contract_syntax::payload_control(tag, attrs);
            supply(name, supplied(&a.name, control, args, scope, types));
        }
    });

    if purpose == Purpose::Share {
        for name in &bare {
            found.entry(name).or_default();
        }
    }
    if agree && reads.is_disjoint(&bare) {
        all.insert(name, Some(found));
    }
}

/// The types of `args`, if each is known without the caller.
fn argument_types(args: &[Expr], scope: &Scope, types: &Types) -> Option<Vec<Ty>> {
    let ty = |arg| contract_types::infer(arg, scope, &types.shapes).ok();
    args.iter()
        .map(|arg| ty(arg).filter(Ty::is_complete))
        .collect()
}

/// The types of the values that a handler for `event` calls its action with, without the
/// event's optional record.
fn supplied(
    event: &str,
    control: Option<&str>,
    args: &[Expr],
    scope: &Scope,
    types: &Types,
) -> Option<Vec<Ty>> {
    let mut params = argument_types(args, scope, types)?;
    for (_, ty) in contract_types::handler_parameters(event, control) {
        params.push(match ty {
            "bool" => Ty::Bool,
            "number" => Ty::Number,
            "string" => Ty::String,
            _ => return None,
        });
    }
    let event = contract_syntax::typed_event(event, control);
    contract_analyze::handler_accepts(event, args.len(), &params).then_some(params)
}
