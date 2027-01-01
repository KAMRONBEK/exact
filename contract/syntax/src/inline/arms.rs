//! What an expansion makes of a condition whose value is constant.

use super::*;

/// Which arms of a constant condition to expand.
#[derive(Clone, Copy)]
pub(super) enum Expansion {
    Full(Places),
    /// What the checks read: [`Self::Full`] with one body of each component it retains
    /// ([`Expanded::unexpanded`]).
    Checked {
        bodies: bool,
        places: Places,
    },
    Typed,
    /// Without an arm that a call's argument excludes. Unless `owning`, a taken arm can also
    /// replace its condition ([`Ctx::folds`]).
    Pruned {
        owning: bool,
        places: Places,
    },
}

/// What an expansion holds for the places that draw one fill.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Places {
    /// Nodes of their own, as lowering needs them.
    Own,
    /// The nodes of the first ([`Expanded::repeats`]).
    Shared,
    /// Those too, in an expansion for the checks ([`Expanded::thunks_left_out`]).
    Checked,
}

impl Places {
    /// For an expansion that the checks read.
    pub(super) fn checked(repeats: bool) -> Self {
        if repeats {
            Self::Checked
        } else {
            Self::Own
        }
    }
}

impl Expansion {
    pub(super) fn owning(self) -> bool {
        !matches!(self, Self::Pruned { owning: false, .. })
    }

    pub(super) fn places(self) -> Places {
        match self {
            Self::Full(places) | Self::Checked { places, .. } | Self::Pruned { places, .. } => {
                places
            }
            Self::Typed => Places::Own,
        }
    }

    pub(super) fn prunes(self) -> bool {
        matches!(self, Self::Pruned { .. })
    }
}

/// Whether `cond` always holds or never does, including through a negation or a parameter type.
pub fn settled(cond: &Expr) -> Option<bool> {
    use crate::ast::BinOp::{And, Eq, Ne, Or};
    match untyped(cond) {
        Expr::Bool(b, _) => Some(*b),
        Expr::Unary(crate::ast::UnOp::Not, e, _) => settled(e).map(|b| !b),
        // Keep a live operand even when the other side would short-circuit.
        Expr::Binary(And, l, r, _) => Some(settled(l)? & settled(r)?),
        Expr::Binary(Or, l, r, _) => Some(settled(l)? | settled(r)?),
        Expr::Binary(op @ (Eq | Ne), l, r, _) => {
            let same = match (untyped(l), untyped(r)) {
                (Expr::Str(a, _), Expr::Str(b, _)) => a == b,
                (Expr::Bool(a, _), Expr::Bool(b, _)) => a == b,
                (
                    Expr::EnumVariant {
                        enum_name: left,
                        variant: a,
                        args: x,
                        ..
                    },
                    Expr::EnumVariant {
                        enum_name: right,
                        variant: b,
                        args: y,
                        ..
                    },
                ) if left == right && x.is_empty() && y.is_empty() => a == b,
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

/// An `if` that is ready to inline.
struct Opened<'a> {
    tag: u32,
    cond: Expr,
    then: &'a [Node],
    otherwise: &'a [Node],
    /// The route visit around an arm that has one of its own.
    prev_route: Option<Option<RouteVisit>>,
}

/// Inline an `if`. The stack holds this frame under every view site in its
/// arms, so the work before and after the arms is in functions of its own.
#[inline(never)]
pub(super) fn inline_when(
    cond: &Expr,
    then: &[Node],
    otherwise: &[Node],
    span: crate::Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let provides = ctx.provides.len();
    let mut opened = match open_when(cond, then, otherwise, subst, ctx) {
        Ok(opened) => opened,
        Err(arm) => {
            out.append(&mut inline_nodes(arm, subst, ctx));
            return;
        }
    };
    let in_element = enter_shown(&opened, ctx);
    let then = inline_children(opened.then, 0, subst, ctx);
    ctx.leave_arm(in_element);
    let in_element = enter_hidden(&mut opened, provides, span, ctx);
    let otherwise = inline_children(opened.otherwise, 1, subst, ctx);
    ctx.leave_arm(in_element);
    push_when(opened, then, otherwise, span, out);
}

/// Decides what an `if` expands to: both arms, or one arm (`Err`) in its place.
#[inline(never)]
fn open_when<'a>(
    written: &Expr,
    then: &'a [Node],
    otherwise: &'a [Node],
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
) -> Result<Box<Opened<'a>>, &'a [Node]> {
    let cond = subst_expr(written, subst);
    // Later tags stay those of the full expansion, which names their call sites.
    let tag = ctx.tag();
    let prunes = ctx.mode.prunes();
    let selected = settled(&cond);
    if let Some(selected) = selected.filter(|_| ctx.folds([then, otherwise])) {
        if !ctx.mode.owning() {
            return Err(if selected { then } else { otherwise });
        }
        ctx.folded_arms |= !prunes;
    }
    let prev_route = routes::route_arm_match(written).map(|(routes, entry)| {
        ctx.route_entry.replace(RouteVisit {
            routes,
            entry,
            parent_instance: ctx.instance,
            depth: ctx.gates.len() + 1 + usize::from(routes::asks_guards(then)),
        })
    });
    if let Some(visit) =
        (ctx.route_entry.as_ref()).filter(|_| prev_route.is_some() && ctx.visit_visible.is_some())
    {
        ctx.provides
            .push(Provided::visit_visible(visit, written.span()));
    }
    // Only substitution can trigger another expansion. A constant written in
    // the view keeps both arms, and an empty excluded arm saves no work.
    let decided = selected.filter(|&taken| {
        let excluded = if taken { otherwise } else { then };
        !excluded.is_empty() && settled(written).is_none()
    });
    if let Some(taken) = decided.filter(|_| !prunes) {
        ctx.decided_arms = true;
        let excluded = if taken { otherwise } else { then };
        ctx.excluded_calls |= vnext::mounts(excluded);
    }
    let (then, otherwise): (&[Node], &[Node]) = match decided.filter(|_| prunes) {
        Some(true) => (then, &[]),
        Some(false) => (&[], otherwise),
        None => (then, otherwise),
    };
    Ok(Box::new(Opened {
        tag,
        cond,
        then,
        otherwise,
        prev_route,
    }))
}

/// Enter the arm that the condition shows.
#[inline(never)]
fn enter_shown(opened: &Opened<'_>, ctx: &mut Ctx<'_>) -> bool {
    ctx.enter_arm(opened.tag, 0, Gate::Shown(opened.cond.clone()))
}

/// Enter the arm that the condition hides, outside the route visit of the shown one.
#[inline(never)]
fn enter_hidden(
    opened: &mut Opened<'_>,
    provides: usize,
    span: crate::Span,
    ctx: &mut Ctx<'_>,
) -> bool {
    if let Some(prev) = opened.prev_route.take() {
        ctx.route_entry = prev;
        ctx.provides.truncate(provides);
    }
    let cond = Box::new(opened.cond.clone());
    let hidden = Expr::Unary(crate::ast::UnOp::Not, cond, span);
    ctx.enter_arm(opened.tag, 1, Gate::Shown(hidden))
}

#[inline(never)]
fn push_when(
    opened: Box<Opened<'_>>,
    then: Vec<Node>,
    otherwise: Vec<Node>,
    span: crate::Span,
    out: &mut Vec<Node>,
) {
    let Opened { tag, cond, .. } = *opened;
    out.push(Node::When {
        tag,
        cond,
        then: then.into(),
        otherwise: otherwise.into(),
        span,
    });
}

#[inline(never)]
pub(super) fn inline_match(
    subject: &Expr,
    some: &(String, Nodes),
    none: &[Node],
    span: crate::Span,
    subst: &mut Subst<'_, Expr>,
    ctx: &mut Ctx<'_>,
    out: &mut Vec<Node>,
) {
    let tag = ctx.tag();
    let body = ctx.in_arm(tag, 0, Gate::Option, |ctx| {
        inline_children(&some.1, 0, subst, ctx)
    });
    let none = ctx.in_arm(tag, 1, Gate::Option, |ctx| {
        inline_children(none, 1, subst, ctx)
    });
    out.push(Node::Match {
        tag,
        subject: subst_expr(subject, subst),
        some: (some.0.clone(), body.into()),
        none: none.into(),
        span,
    });
}
