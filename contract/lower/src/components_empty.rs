//! Props that settle part of a component when a call passes them `""` or `false`: an `if` that
//! such a prop closes, and a reference such as `popovertarget` that then names nothing.

use crate::components_admit::names_elsewhere;
use crate::labelled_by::untyped;
use contract_syntax::{Attr, Component, Expr, File, Node, TypeExpr};
use std::collections::{BTreeMap, BTreeSet};

/// The props of each component that a call must pass empty to share its body.
pub(crate) type EmptyProps = BTreeMap<String, BTreeSet<String>>;

fn props_of<'a>(c: &'a Component, types: &[&str]) -> BTreeSet<&'a str> {
    let typed = c
        .props
        .iter()
        .filter(|p| matches!(&p.ty, Some(TypeExpr::Named(ty, _)) if types.contains(&ty.as_str())));
    typed.map(|p| p.name.as_str()).collect()
}

/// The calls in `c`, each with the names bound around it.
fn calls(c: &Component) -> Vec<(&str, &[Attr], Vec<&str>)> {
    let mut found = Vec::new();
    let mut lists = vec![(&c.view[..], Vec::new())];
    while let Some((nodes, bound)) = lists.pop() {
        for n in nodes {
            if let Node::Use { name, args, .. } = n {
                found.push((name.as_str(), &args[..], bound.clone()));
            }
            lists.extend(n.scoped_child_lists().map(|(list, binds)| {
                let mut bound = bound.clone();
                bound.extend(binds.iter());
                (list, bound)
            }));
        }
    }
    found
}

/// Whether a call of `name` passes `""` or `false` for each of `props`, or a name that `empty`
/// accepts. A default is written outside the caller, so no name in it is the caller's.
pub(crate) fn passes(
    file: &File,
    name: &str,
    args: &[Attr],
    props: &BTreeSet<String>,
    empty: impl Fn(&str) -> bool,
) -> bool {
    props.iter().all(|prop| {
        let given = args.iter().find(|a| a.name == *prop).map(|a| &a.value);
        match given.or_else(|| file.prop_default(name, prop)).map(untyped) {
            Some(Expr::Str(s, _)) => s.is_empty(),
            Some(Expr::Bool(value, _)) => !value,
            Some(Expr::Ident(from, _)) => given.is_some() && empty(from),
            _ => false,
        }
    })
}

/// The props that close an `if` around each node of `c` that `needs` one, or the first
/// node under no such `if`.
pub(crate) fn guards_of<'a>(
    c: &'a Component,
    needs: &dyn Fn(&Node) -> bool,
) -> Result<BTreeSet<String>, &'a Node> {
    fn go<'a>(
        nodes: &'a [Node],
        guard: Option<&'a str>,
        bound: &mut Vec<&'a str>,
        props: &BTreeSet<&str>,
        needs: &dyn Fn(&Node) -> bool,
        found: &mut BTreeSet<String>,
    ) -> Result<(), &'a Node> {
        for n in nodes {
            if needs(n) {
                found.insert(guard.ok_or(n)?.to_owned());
            }
            let mut inside = guard;
            if let Node::When { cond, .. } = n {
                inside = guard.or_else(|| {
                    contract_syntax::inline::guard_name(cond)
                        .filter(|name| props.contains(name) && !bound.contains(name))
                });
            }
            for (list, binds) in n.scoped_child_lists() {
                let mark = bound.len();
                bound.extend(binds.iter());
                go(list, inside, bound, props, needs, found)?;
                bound.truncate(mark);
                // The condition closes only the first arm of an `if`.
                inside = guard;
            }
        }
        Ok(())
    }
    let props = props_of(c, &["string", "bool"]);
    let mut found = BTreeSet::new();
    go(&c.view, None, &mut Vec::new(), &props, needs, &mut found)?;
    Ok(found)
}

/// Add to `guards` the props that a component in `keep` hands on to one of them.
pub(crate) fn forward(file: &File, keep: &BTreeSet<String>, mut guards: EmptyProps) -> EmptyProps {
    if guards.is_empty() {
        return guards;
    }
    let kept: Vec<_> = (file.components.iter().skip(1))
        .filter(|c| keep.contains(&c.name))
        .map(|c| (c, props_of(c, &["string", "bool"]), calls(c)))
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        for (c, props, calls) in &kept {
            for (callee, args, bound) in calls {
                let Some(needed) = guards.get(*callee) else {
                    continue;
                };
                let handed: Vec<_> = (args.iter().filter(|a| needed.contains(&a.name)))
                    .filter_map(|a| match untyped(&a.value) {
                        Expr::Ident(from, _) => Some(from),
                        _ => None,
                    })
                    .filter(|from| props.contains(from.as_str()) && !bound.contains(&from.as_str()))
                    .cloned()
                    .collect();
                for from in handed {
                    changed |= guards.entry(c.name.clone()).or_default().insert(from);
                }
            }
        }
    }
    guards
}

/// What has to be `""` for the values that one component checks to be `""`.
struct Emptied<'a> {
    strings: BTreeSet<&'a str>,
    derives: BTreeMap<&'a str, &'a Expr>,
    /// The derives already followed. Each adds its props once, so a chain takes one step a link.
    followed: BTreeSet<&'a str>,
    props: BTreeSet<String>,
}

impl<'a> Emptied<'a> {
    fn new(c: &'a Component) -> Self {
        Self {
            strings: props_of(c, &["string"]),
            derives: (c.derives.iter())
                .map(|d| (d.name.as_str(), &d.expr))
                .collect(),
            followed: BTreeSet::new(),
            props: BTreeSet::new(),
        }
    }

    /// Whether `value` is `""` when some props are, which it adds to `props`.
    fn follow(&mut self, value: &'a Expr, bound: &[&str]) -> bool {
        match untyped(value) {
            Expr::Str(s, _) => s.is_empty(),
            Expr::Ternary(_, yes, no, _) => self.follow(yes, bound) && self.follow(no, bound),
            Expr::Ident(name, _) if bound.contains(&name.as_str()) => false,
            Expr::Ident(name, _) => match self.derives.get(name.as_str()) {
                Some(&derive) => !self.followed.insert(name) || self.follow(derive, &[]),
                None => {
                    self.strings.contains(name.as_str()) && {
                        self.props.insert(name.clone());
                        true
                    }
                }
            },
            _ => false,
        }
    }
}

/// For each component in `naming`, which itself or through a call names an `id` elsewhere, the
/// props that leave it naming nothing when they are `""`. `None` when no props do.
pub(crate) fn names_nothing<'a>(
    file: &'a File,
    naming: BTreeSet<&'a str>,
) -> BTreeMap<&'a str, Option<BTreeSet<String>>> {
    let mut parts = Vec::new();
    let mut nothing = BTreeMap::new();
    for c in (file.components.iter()).filter(|c| naming.contains(c.name.as_str())) {
        let mut own = Emptied::new(c);
        let empty = (names_elsewhere(c).into_iter()).all(|(id, bound)| own.follow(id, &bound));
        nothing.insert(c.name.as_str(), empty.then(|| own.props.clone()));
        let mut calls = calls(c);
        calls.retain(|(callee, ..)| naming.contains(callee));
        parts.push((c.name.as_str(), own, calls));
    }
    let mut changed = true;
    while changed {
        changed = false;
        for (name, own, calls) in &mut parts {
            let Some(before) = nothing[name].as_ref().map(BTreeSet::len) else {
                continue;
            };
            let empty = calls.iter().all(|(callee, args, bound)| {
                nothing[callee].as_ref().is_some_and(|props| {
                    props.iter().all(|prop| {
                        let given = args.iter().find(|a| a.name == *prop).map(|a| &a.value);
                        match given {
                            Some(value) => own.follow(value, bound),
                            None => matches!(file.prop_default(callee, prop).map(untyped),
                                Some(Expr::Str(s, _)) if s.is_empty()),
                        }
                    })
                })
            });
            if !empty || own.props.len() != before {
                nothing.insert(name, empty.then(|| own.props.clone()));
                changed = true;
            }
        }
    }
    nothing
}
