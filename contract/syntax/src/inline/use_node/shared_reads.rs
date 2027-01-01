//! Evaluates a computed prop or inject once for all the reads that one expansion makes.
use super::*;

/// The computed props and injects whose reads one evaluation can share. A prop that
/// reads the clock is left to each read.
pub(super) fn shared_props(
    c: &Component,
    child_subst: &BTreeMap<String, Expr>,
    ctx: &Ctx<'_>,
) -> BTreeSet<String> {
    c.props
        .iter()
        .chain(&c.injects)
        .filter(|p| !p.ty.as_ref().is_some_and(is_action))
        .filter(|p| computed(&child_subst[&p.name]))
        .filter(|p| shareable(&child_subst[&p.name], ctx))
        .map(|p| p.name.clone())
        .collect()
}

/// Share the instance's repeated computed prop and inject reads in its
/// renamed view (`share_view_props`).
pub(super) fn share_instance_props(
    c: &Component,
    view: &mut Cow<'_, [Node]>,
    charged: &BTreeSet<&str>,
    derives: &[(&Binding, Expr)],
    shared: &BTreeSet<String>,
    placed: bool,
    ctx: &Ctx<'_>,
) -> Result<(), SyntaxError> {
    // Without derives, placement sees each expression as written. Keep the
    // view borrowed when placement would copy every expression unchanged.
    if shared.is_empty()
        || (derives.is_empty()
            && Node::walk(view)
                .flat_map(Node::exprs)
                .all(|e| derives::share_props_trivial(e, shared)))
    {
        return Ok(());
    }
    let derive_map = derives
        .iter()
        .map(|(d, e)| (d.name.clone(), e.clone()))
        .collect();
    let readers = derives
        .iter()
        .filter_map(|(d, e)| expr_mentions_free(e, charged).then_some(d.name.as_str()));
    let readers: BTreeSet<_> = readers.chain(charged.iter().copied()).collect();
    let shared_refs = shared.iter().map(String::as_str).collect();
    // A binder needs the names free in all replacements. Compute them once
    // for the view, leaving each binder before the next expression.
    let mut subst = Subst::values(&derive_map, ctx.records);
    let mut place = |e: &Expr| {
        // A single name keeps its derive by name. Its placement limits were
        // checked with the derive unless that attempt failed.
        if matches!(
            e,
            Expr::Str(..) | Expr::Number(..) | Expr::Bool(..) | Expr::None(_)
        ) || placed && matches!(e, Expr::Ident(..))
        {
            return Ok(e.clone());
        }
        let expanded = if derives.is_empty() {
            Cow::Borrowed(e)
        } else {
            Cow::Owned(subst_expr(e, &mut subst))
        };
        if !expr_mentions_free(&expanded, &shared_refs) {
            return Ok(e.clone());
        }
        // Check the whole binding, including reads through derives. A callback can
        // repeat a load, and two readers can spend the same prop's list steps.
        // Keep the enclosing let in those cases. Otherwise leave the derive by name.
        let bound = derives::share_props(&expanded, shared, &c.name)?;
        let mut uses = e
            .walk()
            .filter(|v| matches!(v, Expr::Ident(n, _) if readers.contains(n.as_str())));
        if derives.is_empty()
            || (uses.nth(1).is_some()
                && bound.walk().any(
                    |v| matches!(v, Expr::Let { name, .. } if charged.contains(name.as_str())),
                ))
            || e.walk().any(|v| matches!(v, Expr::Arrow { .. }))
        {
            Ok(bound)
        } else if expr_mentions_free(e, &shared_refs) {
            derives::share_props(e, shared, &c.name)
        } else {
            Ok(e.clone())
        }
    };
    let actions = c
        .actions
        .iter()
        .map(|a| a.name.clone())
        .chain(
            c.props
                .iter()
                .chain(&c.injects)
                .filter(|p| p.ty.as_ref().is_some_and(is_action))
                .map(|p| p.name.clone()),
        )
        .collect();
    share_view_props(view.to_mut(), &mut place, &actions, ctx)
}

pub(super) fn computed(mut e: &Expr) -> bool {
    while let Expr::Typed(inner, _, _) = e {
        e = inner;
    }
    !matches!(
        e,
        Expr::Ident(..) | Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(_)
    )
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in super::super) enum Reader<'a> {
    Call(&'a str),
    Derive(&'a str),
}

pub(super) fn shareable(e: &Expr, ctx: &Ctx<'_>) -> bool {
    let readers = ctx.clock_readers.get_or_init(|| clock_readers(ctx.file));
    // Placement can bind a prop with the same name as a root clock derive.
    // Only matching value names need a second walk that tracks their scope.
    let mut derives = BTreeSet::new();
    for read in reads(e).filter(|r| readers.contains(r)) {
        match read {
            Reader::Call(_) => return false,
            Reader::Derive(name) => {
                derives.insert(name);
            }
        }
    }
    !expr_mentions_free(e, &derives)
}

fn reads(e: &Expr) -> impl Iterator<Item = Reader<'_>> {
    e.walk().filter_map(|e| match e {
        Expr::Call(name, _, _) => Some(Reader::Call(name)),
        Expr::Ident(name, _) => Some(Reader::Derive(name)),
        _ => None,
    })
}

/// Follow dependencies from the clock to its readers once per expansion.
fn clock_readers(file: &File) -> BTreeSet<Reader<'_>> {
    use Reader::{Call, Derive};
    let fns = file.fns.iter().map(|f| (Call(&f.name), &f.body));
    let derives = &file.components[0].derives;
    let declarations = fns.chain(derives.iter().map(|d| (Derive(&d.name), &d.expr)));
    let clock = Call("performanceNow");
    if !declarations
        .clone()
        .any(|(_, e)| reads(e).any(|r| r == clock))
    {
        return BTreeSet::from([clock]);
    }
    let mut declared = BTreeSet::new();
    let mut users: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (name, expr) in declarations {
        if declared.insert(name) {
            for read in reads(expr) {
                users.entry(read).or_default().push(name);
            }
        }
    }
    let mut readers = BTreeSet::new();
    let mut pending = vec![clock];
    while let Some(name) = pending.pop() {
        readers.insert(name);
        pending.extend(users.remove(&name).unwrap_or_default());
    }
    readers
}

/// A forwarded argument keeps its local bindings. Handlers retain their event-time
/// reads, and an action reference keeps the shape its callee calls.
fn share_view_props(
    nodes: &mut [Node],
    place: &mut impl FnMut(&Expr) -> Result<Expr, SyntaxError>,
    actions: &BTreeSet<String>,
    ctx: &Ctx<'_>,
) -> Result<(), SyntaxError> {
    let names_action =
        |e: &Expr| matches!(e, Expr::Ident(n, _) | Expr::Call(n, _, _) if actions.contains(n));
    for node in nodes {
        let mut refused = None;
        let mut share = |e: &Expr| {
            place(e).unwrap_or_else(|error| {
                refused.get_or_insert(error);
                e.clone()
            })
        };
        match node {
            Node::Element {
                tag,
                positional,
                attrs,
                ..
            } => {
                for e in positional {
                    *e = map_positional(tag, e, &mut share);
                }
                for attr in attrs {
                    if names_action(&attr.value) {
                        continue;
                    }
                    attr.value = map_attr_value(attr, &mut share);
                }
            }
            Node::When { cond, .. } => *cond = share(cond),
            Node::Each { list, key, .. } => {
                *list = share(list);
                *key = share(key);
            }
            Node::Match { subject, .. } => *subject = share(subject),
            Node::MatchArms {
                subject, outcome, ..
            } => {
                *subject = share(subject);
                if let Some(o) = outcome {
                    if let Some(g) = &mut o.gate {
                        **g = share(g);
                    }
                }
            }
            Node::Let { value, .. } => *value = share(value),
            Node::WithStyle { attrs, .. } => {
                for attr in attrs {
                    attr.value = map_attr_value(attr, &mut share);
                }
            }
            Node::Section { attrs, when, .. } => {
                for attr in attrs {
                    attr.value = share(&attr.value);
                }
                if let Some(w) = when {
                    *w = share(w);
                }
            }
            Node::Use { name, args, .. } => {
                let callee = ctx
                    .component_index
                    .get(name.as_str())
                    .map(|&idx| &ctx.file.components[idx]);
                for arg in args {
                    let value = callee.is_some_and(|c| {
                        c.props
                            .iter()
                            .any(|p| p.name == arg.name && !p.ty.as_ref().is_some_and(is_action))
                    });
                    if value && !names_action(&arg.value) {
                        arg.value = share(&arg.value);
                    }
                }
            }
            Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
        }
        if let Some(error) = refused {
            return Err(error);
        }
        for children in node.child_lists_mut() {
            share_view_props(children, place, actions, ctx)?;
        }
    }
    Ok(())
}
