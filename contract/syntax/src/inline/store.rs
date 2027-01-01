//! One instance of a store: its members, named by the alias of the component that owns it, with
//! the arguments in place of its parameters (LLP 1035.005.004 D2).

use super::*;
use crate::stores::Of;

/// The members of `store` at `store alias = Store(args)`, ready to be spliced into its owner.
/// They are named by the alias, never by the store, so two instances in one owner stay apart.
/// `args` also has the file's names that the owner gives another meaning.
pub(crate) fn instance(store: &Component, alias: &str, args: &BTreeMap<String, Expr>) -> Component {
    // `operation(saved)` reads a state that is named after the mutation, and `on failed(e):` is an
    // action that is.
    let named = |name: &str| match name.strip_prefix('@').and_then(|n| n.split_once(':')) {
        Some((kind, member)) => format!("@{kind}:{alias}.{member}"),
        None => format!("{alias}.{name}"),
    };
    let values = (store.states.iter().chain(&store.derives).map(|b| &b.name))
        .chain(store.resources.iter().map(|r| &r.name))
        .chain(store.mutations.iter().map(|m| &m.name));
    let actions = store.actions.iter().map(|a| &a.name);
    let value_names: BTreeSet<String> = values.clone().chain(args.keys()).cloned().collect();
    let names: BTreeMap<String, String> = (values.chain(actions))
        .map(|name| (name.clone(), named(name)))
        .collect();
    let mut map = args.clone();
    map.extend(
        (names.iter()).map(|(name, to)| (name.clone(), Expr::Ident(to.clone(), store.span))),
    );
    // A record's constructor is not called `save`; no call's head but an action's is replaced.
    let records = BTreeSet::new();
    let subst = || Subst::new(&map, &records).with_value_only(&value_names);
    let binding = |b: &Binding| Binding {
        name: names[&b.name].clone(),
        expr: subst_expr(&b.expr, &mut subst()),
        span: b.span,
    };
    let member =
        |(name, span): &(String, crate::Span)| (names.get(name).unwrap_or(name).clone(), *span);
    Component {
        states: store.states.iter().map(binding).collect(),
        derives: store.derives.iter().map(binding).collect(),
        resources: (store.resources.iter())
            .map(|r| ResourceDecl {
                name: names[&r.name].clone(),
                ..subst::subst_resource(r, &mut subst())
            })
            .collect(),
        mutations: (store.mutations.iter())
            .map(|m| {
                let mut m: MutationDecl = m.clone();
                m.name = names[&m.name].clone();
                m.refreshes = m.refreshes.iter().map(member).collect();
                m.then = m.then.as_ref().map(member);
                m.failed = m.failed.as_ref().map(member);
                if let Some(owner) = m.keep.as_mut().and_then(|k| k.owner.as_mut()) {
                    *owner = subst_expr(owner, &mut subst());
                }
                m
            })
            .collect(),
        actions: (store.actions.iter())
            .map(|a| Action {
                name: names[&a.name].clone(),
                ..subst::subst_action(a, &mut subst(), &names)
            })
            .collect(),
        ..Component::default()
    }
}

/// Every expression in the members of `store`, without the operands of each.
pub(crate) fn exprs(store: &Component) -> Vec<&Expr> {
    let bindings = store.states.iter().chain(&store.derives);
    let mut exprs: Vec<&Expr> = bindings.map(|b| &b.expr).collect();
    for r in &store.resources {
        exprs.extend(r.args.iter().chain(&r.gate));
        exprs.extend(r.placeholder.iter().flat_map(|p| &p.args));
        exprs.extend(
            r.each
                .iter()
                .flat_map(|e| std::iter::once(&e.list).chain(&e.key)),
        );
        exprs.extend(r.pages.iter().map(|p| &p.next));
    }
    let kept = store.mutations.iter().filter_map(|m| m.keep.as_ref());
    exprs.extend(kept.filter_map(|k| k.owner.as_ref()));
    exprs.extend(store.actions.iter().flat_map(Action::exprs));
    exprs
}

/// Each place in `store` that reads one of its parameters, with the parameter's name. Once the
/// store is lifted, its owner has the argument there.
pub(crate) fn parameter_uses(store: &Component) -> Vec<(String, crate::Span)> {
    // No author can write this mark, so a local with the parameter's name is not taken for it.
    const MARK: &str = "@parameter:";
    let marked = |p: &Param| {
        let mark = Expr::Ident(format!("{MARK}{}", p.name), p.span);
        (p.name.clone(), mark)
    };
    let one = instance(store, "@", &store.props.iter().map(marked).collect());
    let read = exprs(&one).into_iter().flat_map(Expr::walk);
    read.filter_map(|e| match e {
        Expr::Ident(name, span) => Some((name.strip_prefix(MARK)?.to_owned(), *span)),
        _ => None,
    })
    .collect()
}

/// A `match` on a resource or mutation of an injected store names the request that its owner
/// made. Find it, and the visit it belongs to, in the status that the owner provides.
pub(super) fn bind_statuses(
    c: &Component,
    n: u32,
    values: &BTreeMap<String, Expr>,
    view: &mut subst::Resources,
    action_visits: &mut BTreeMap<String, Expr>,
    captures: &mut Vec<(Param, Expr, String)>,
) {
    for injected in &c.stores.injected {
        for read in injected
            .reads
            .iter()
            .filter(|r| r.of == Of::Status("pending"))
        {
            let Some(Expr::Call(_, args, span)) = values.get(&read.name(&injected.alias)) else {
                continue;
            };
            let [Expr::Ident(request, _), rest @ ..] = args.as_slice() else {
                continue;
            };
            let name = format!("{}.{}", injected.alias, read.member);
            view.names.insert(name.clone(), request.clone());
            if let Some(visit) = rest.first().and_then(crate::ast::vnext::visit_id) {
                let held = format!("@capture:{n}:visit:{name}");
                captures.push((
                    Param {
                        name: held.clone(),
                        ty: Some(TypeExpr::Named("number".into(), *span)),
                        span: *span,
                    },
                    visit.clone(),
                    String::new(),
                ));
                view.visits.insert(name.clone(), visit.clone());
                action_visits.insert(name, Expr::Ident(held, *span));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::StoreUse;

    /// The names that both of an owner's two instances of one store would take, where `key` says
    /// what an instance is named by.
    fn shared(key: fn(&StoreUse) -> &str) -> Vec<String> {
        let file = crate::parser::parse_source_partial_raw(
            "component App:\n  store left = Note()\n  store right = Note()\n  view:\n    text left.draft\n\nstore Note():\n  state draft = \"\"\n  derive ready = draft != \"\"\n  action clear:\n    draft = \"\"\n",
            0,
        )
        .ok()
        .unwrap();
        let [owner, store] = file.components.as_slice() else {
            panic!("one owner and one store")
        };
        let [left, right] = [0, 1].map(|at| {
            let one = instance(store, key(&owner.stores.owned[at]), &BTreeMap::new());
            crate::members::declared(&one)
                .map(|(name, ..)| name.to_owned())
                .collect::<BTreeSet<_>>()
        });
        left.intersection(&right).cloned().collect()
    }

    #[test]
    fn instances_are_named_by_their_alias_and_not_by_their_store() {
        assert_eq!(shared(|used| &used.alias), Vec::<String>::new());
        // The seeded fault: named by the store, the two would be one.
        assert_eq!(
            shared(|used| &used.store),
            ["Note.clear", "Note.draft", "Note.ready"]
        );
    }
}
