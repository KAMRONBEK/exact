//! What an expansion makes of a condition whose value is constant.

use super::use_node::decided_arm;
use super::*;

/// Which arms of a constant condition to expand.
#[derive(Clone, Copy)]
pub(super) enum Expansion {
    Full,
    Typed,
    /// Without an arm that a call's argument excludes. Unless `owning`, a taken arm can also
    /// replace its condition ([`Ctx::folds`]).
    Pruned {
        owning: bool,
    },
    /// Every arm but those of a condition that its taken arm replaces.
    Folded,
}

impl Expansion {
    pub(super) fn owning(self) -> bool {
        !matches!(self, Self::Pruned { owning: false } | Self::Folded)
    }

    pub(super) fn prunes(self) -> bool {
        matches!(self, Self::Pruned { .. })
    }
}

/// Whether `cond` always holds or never does. Unlike [`decided_arm`], this sees through a negation
/// and through the parameter type that an operand was given.
pub(super) fn settled(cond: &Expr) -> Option<bool> {
    use crate::ast::BinOp::{Eq, Ne};
    match untyped(cond) {
        Expr::Bool(b, _) => Some(*b),
        Expr::Unary(crate::ast::UnOp::Not, e, _) => settled(e).map(|b| !b),
        Expr::Binary(op @ (Eq | Ne), l, r, _) => {
            let same = match (untyped(l), untyped(r)) {
                (Expr::Str(a, _), Expr::Str(b, _)) => a == b,
                (Expr::Bool(a, _), Expr::Bool(b, _)) => a == b,
                _ => return None,
            };
            Some(same == (*op == Eq))
        }
        _ => None,
    }
}

fn untyped(mut e: &Expr) -> &Expr {
    while let Expr::Typed(inner, _, _) = e {
        e = inner;
    }
    e
}

/// The components for which `own` holds, and those that use one of them.
fn reaching(file: &File, own: impl Fn(&Component) -> bool) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    loop {
        let before = names.len();
        for c in &file.components {
            if own(c) || uses(&c.view, &names) {
                names.insert(c.name.as_str());
            }
        }
        if names.len() == before {
            return names;
        }
    }
}

fn uses(nodes: &[Node], names: &BTreeSet<&str>) -> bool {
    Node::walk(nodes)
        .any(|node| matches!(node, Node::Use { name, .. } if names.contains(name.as_str())))
}

/// What decides whether an arm can stand in the place of its condition.
pub(super) struct Reach<'a> {
    /// Components with state or a derived value, which the arm would own.
    owning: BTreeSet<&'a str>,
    /// Components that ask, send or run a timer. In a file with a request, also those with a state
    /// that starts from another value, because only in an arm may that value come from a request.
    busy: BTreeSet<&'a str>,
}

impl<'a> Reach<'a> {
    fn new(file: &'a File) -> Self {
        let asks = |c: &Component| !(c.resources.is_empty() && c.mutations.is_empty());
        let requests = file.components.iter().any(asks);
        let starts = |s: &Binding| s.expr.walk().any(|e| matches!(e, Expr::Ident(..)));
        Self {
            owning: reaching(file, |c| !(c.states.is_empty() && c.derives.is_empty())),
            busy: reaching(file, |c| {
                asks(c) || !c.tasks.is_empty() || requests && c.states.iter().any(starts)
            }),
        }
    }
}

impl Ctx<'_> {
    /// Whether an arm of a constant condition here takes its place, so that what the arm declares
    /// belongs to the owner around it. An arm that declares nothing stays, and so does the region
    /// that a row, a route's arm, the shell around tabs, a component's root, a request, a timer or
    /// a caller's children need.
    fn folds(&self, arms: [&[Node]; 2]) -> bool {
        if !self.in_element || self.tabs {
            return false;
        }
        let reach = self.reach.get_or_init(|| Reach::new(self.file));
        let fills = |node: &Node| matches!(node, Node::Children { .. } | Node::Slot { .. });
        arms.iter().any(|arm| uses(arm, &reach.owning))
            && !(arms.iter()).any(|arm| uses(arm, &reach.busy) || Node::walk(arm).any(fills))
    }
}

#[inline(never)]
pub(super) fn inline_when(
    cond: &Expr,
    then: &[Node],
    otherwise: &[Node],
    span: crate::Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) -> Result<(), SyntaxError> {
    let written = cond;
    let cond = subst_expr(cond, subst);
    // Later tags stay those of the full expansion, which names their call sites.
    let tag = ctx.tag();
    let prunes = ctx.mode.prunes();
    if let Some(selected) = settled(&cond).filter(|_| ctx.folds([then, otherwise])) {
        if !ctx.mode.owning() {
            let arm = if selected { then } else { otherwise };
            out.extend(inline_nodes(arm, subst, ctx)?);
            return Ok(());
        }
        ctx.folded_arms |= !prunes;
    }
    let prev_route = routes::route_arm_match(written).map(|(route, entry)| {
        ctx.route_entry.replace(RouteVisit {
            route,
            entry,
            parent_instance: ctx.instance,
            depth: ctx.gates.len() + 1 + usize::from(routes::asks_guards(then)),
        })
    });
    let negated = Expr::Unary(crate::ast::UnOp::Not, Box::new(cond.clone()), span);
    let decided = decided_arm(written, &cond, then, otherwise);
    ctx.decided_arms |= !prunes && decided.is_some();
    let (then, otherwise): (&[Node], &[Node]) = match decided.filter(|_| prunes) {
        Some(true) => (then, &[]),
        Some(false) => (&[], otherwise),
        None => (then, otherwise),
    };
    let shown = Gate::Shown(cond.clone());
    let then = ctx.in_arm(tag, 0, shown, |ctx| inline_nodes(then, subst, ctx));
    if let Some(prev) = prev_route {
        ctx.route_entry = prev;
    }
    let hidden = Gate::Shown(negated);
    let otherwise = ctx.in_arm(tag, 1, hidden, |ctx| inline_nodes(otherwise, subst, ctx));
    out.push(Node::When {
        tag,
        cond,
        then: then?,
        otherwise: otherwise?,
        span,
    });
    Ok(())
}
