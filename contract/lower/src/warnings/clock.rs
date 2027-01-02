use super::{screens, MAX_WARNINGS};
use crate::repeats::{Once, Repeats};
use crate::LowerError;
use contract_syntax::{BinOp, Component, Expr, FnDecl, Node, Stmt, TemplatePart, UnOp};
use exact_plan::Stdlib;
use std::collections::{BTreeMap, BTreeSet};

/// What a number may be, as far as the clock goes: a bit set. A value may
/// be several (a state assigned a reading in one action and a duration in
/// another). The empty set is a state or derive not yet resolved, which
/// adds nothing to what reads it (see `performance_now`).
type Kinds = u8;
/// A reading of `performanceNow()`, the milliseconds since this launch, or
/// a number made from one: a launch-relative time.
const TIME: Kinds = 1;
/// One reading less another: a span of time, the same on every launch.
const SPAN: Kinds = 2;
/// A value the source writes, or one of no clock (a literal, a count, a
/// truth, a call of literals).
const CONST: Kinds = 4;
/// A value the compiler cannot see (a source's field, a parameter): taken,
/// as an anchor, to be on the clock.
const UNSEEN: Kinds = 8;
/// The launch's wall-clock origin, `epochAtZero`.
const EPOCH: Kinds = 16;
const ALL: [Kinds; 5] = [TIME, SPAN, CONST, UNSEEN, EPOCH];

/// One kind with another, under `op`: a time with the origin added is the
/// wall-clock time, with a span added a later time; the origin with any other
/// number added or taken away is still an origin; a time less a time or
/// an unseen anchor is a span, less a constant, a span or the origin still
/// a time; otherwise what either is, a constant only when both are.
fn pair(op: BinOp, x: Kinds, y: Kinds) -> Kinds {
    let join = if x == y || y == CONST {
        x
    } else if x == CONST {
        y
    } else {
        x | y
    };
    match op {
        BinOp::Add if x | y == TIME | EPOCH => UNSEEN,
        BinOp::Add | BinOp::Sub if x == EPOCH && y != TIME => EPOCH,
        BinOp::Add if y == EPOCH => EPOCH,
        BinOp::Add if x | y == TIME | SPAN => TIME,
        BinOp::Sub if x == TIME => match y {
            TIME | UNSEEN => SPAN,
            _ => TIME,
        },
        BinOp::Sub if y == TIME => TIME,
        _ => join,
    }
}

/// `op` over every kind `a` may be and every kind `b` may be: monotone, so
/// the names' kinds only grow. Either side unresolved, nothing yet.
fn arith(op: BinOp, a: Kinds, b: Kinds) -> Kinds {
    let mut out = 0;
    for x in ALL.into_iter().filter(|x| a & x != 0) {
        for y in ALL.into_iter().filter(|y| b & y != 0) {
            out |= pair(op, x, y);
        }
    }
    out
}

/// What the expanded root's names may hold, as far as the clock goes.
struct Clock<'a> {
    fns: &'a [FnDecl],
    /// Each state's and derive's kinds, from what is assigned to it; empty
    /// while not yet resolved.
    names: BTreeMap<String, Kinds>,
}

impl Clock<'_> {
    /// Whether `e` may be a launch-relative time.
    fn mark(&self, e: &Expr, locals: &[(String, Kinds)], depth: u32) -> bool {
        self.kinds(e, locals, depth) & TIME != 0
    }

    /// What `e` may be (`pair`). `depth` bounds a `fn`'s expansion.
    fn kinds(&self, e: &Expr, locals: &[(String, Kinds)], depth: u32) -> Kinds {
        let k = |e: &Expr| self.kinds(e, locals, depth);
        match e {
            Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(_) => CONST,
            Expr::Ident(name, _) => match locals.iter().rev().find(|(n, _)| n == name) {
                Some(&(_, kinds)) => kinds,
                None => self.names.get(name).copied().unwrap_or(UNSEEN),
            },
            Expr::Member(_, field, _) if field == "epochAtZero" => EPOCH,
            Expr::Member(inner, _, _) => UNSEEN | (k(inner) & (TIME | EPOCH)),
            Expr::Call(name, args, _) => {
                if let Some(f) = self.fns.iter().find(|f| &f.name == name) {
                    if depth == 0 {
                        return args.iter().fold(UNSEEN, |acc, a| acc | k(a));
                    }
                    let bound: Vec<(String, Kinds)> = f
                        .params
                        .iter()
                        .zip(args)
                        .map(|(p, a)| (p.name.clone(), k(a)))
                        .collect();
                    return self.kinds(&f.body, &bound, depth - 1);
                }
                match Stdlib::from_name(name) {
                    Some(Stdlib::PerformanceNow) => TIME,
                    // A count, a position or a truth is no time.
                    Some(f) if f.returns() == "bool" => CONST,
                    Some(Stdlib::Length | Stdlib::IndexOf) => CONST,
                    // An index chooses what is read and is not in the answer.
                    Some(Stdlib::At | Stdlib::Slice) => args.first().map_or(UNSEEN, k),
                    _ => args
                        .iter()
                        .map(k)
                        .reduce(|a, b| arith(BinOp::Mul, a, b))
                        .unwrap_or(UNSEEN),
                }
            }
            Expr::Binary(op, a, b, _) => match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                    arith(*op, k(a), k(b))
                }
                _ => CONST,
            },
            Expr::Unary(UnOp::Neg, inner, _) => k(inner),
            Expr::Unary(..) => CONST,
            Expr::Ternary(_, a, b, _) => k(a) | k(b),
            Expr::Match {
                subject,
                var,
                some,
                none,
                ..
            } => {
                let mut inner = locals.to_vec();
                inner.push((var.clone(), k(subject)));
                self.kinds(some, &inner, depth) | k(none)
            }
            Expr::Let {
                name, value, body, ..
            } => {
                let mut inner = locals.to_vec();
                inner.push((name.clone(), k(value)));
                self.kinds(body, &inner, depth)
            }
            Expr::Template(parts, _) => parts.iter().fold(CONST, |acc, p| match p {
                TemplatePart::Expr(e) => acc | (k(e) & TIME),
                TemplatePart::Text(_) => acc,
            }),
            Expr::List(items, _) | Expr::EnumVariant { args: items, .. } => {
                items.iter().fold(0, |acc, e| acc | k(e))
            }
            Expr::RecordUpdate { base, fields, .. } => {
                fields.iter().fold(k(base), |acc, e| acc | k(e))
            }
            Expr::Some(inner, _)
            | Expr::NamedArg(_, inner, _)
            | Expr::Typed(inner, _, _)
            | Expr::ParseId { expr: inner, .. } => k(inner),
            Expr::EnumMatch { subject, arms, .. } => {
                let subj = k(subject);
                arms.iter().fold(0, |acc, arm| {
                    let mut inner = locals.to_vec();
                    for b in arm.pattern.bindings() {
                        if b != "_" {
                            inner.push((b.clone(), subj));
                        }
                    }
                    acc | self.kinds(&arm.body, &inner, depth)
                })
            }
            Expr::OutcomeIs { subject, .. } => k(subject),
            Expr::Hole(_) => 0,
            Expr::Arrow { body, .. } => k(body),
        }
    }
}

fn visit_clock_statements(
    clock: &Clock<'_>,
    body: &[Stmt],
    locals: &mut Vec<(String, Kinds)>,
    visit: &mut impl FnMut(&Stmt, &[(String, Kinds)]),
) {
    let of = |s: &Stmt, locals: &[(String, Kinds)]| match s {
        Stmt::Let { expr, .. }
        | Stmt::Match { subject: expr, .. }
        | Stmt::MatchArms { subject: expr, .. } => clock.kinds(expr, locals, 4),
        _ => 0,
    };
    visit_statements(body, locals, &of, visit);
}

/// Each statement of `body` with the locals in scope and what `of` says of the value each
/// is bound to. Over a branch, a local without a name holds what `of` says of its condition.
pub(super) fn visit_statements<'a, L: Clone>(
    body: &'a [Stmt],
    locals: &mut Vec<(String, L)>,
    of: &impl Fn(&Stmt, &[(String, L)]) -> L,
    visit: &mut impl FnMut(&'a Stmt, &[(String, L)]),
) {
    let scope = locals.len();
    for s in body {
        visit(s, locals);
        let arms: &[(&[String], &[Stmt])] = match s {
            Stmt::Let { name, .. } => {
                locals.push((name.clone(), of(s, locals)));
                continue;
            }
            Stmt::Call { body, .. } => {
                visit_statements(body, locals, of, visit);
                continue;
            }
            Stmt::If {
                then, otherwise, ..
            } => &[(&[], then), (&[], otherwise)],
            Stmt::Match { some, none, .. } => {
                &[(std::slice::from_ref(&some.0), &some.1), (&[], none)]
            }
            Stmt::MatchArms { arms, .. } => &arms
                .iter()
                .map(|arm| (arm.pattern.bindings(), arm.body.as_slice()))
                .collect::<Vec<_>>(),
            Stmt::Assign { .. }
            | Stmt::Command { .. }
            | Stmt::Send { .. }
            | Stmt::Refresh { .. }
            | Stmt::More { .. }
            | Stmt::Retry { .. } => continue,
        };
        let value = of(s, locals);
        for (names, body) in arms {
            let mark = locals.len();
            locals.push((String::new(), value.clone()));
            let names = names.iter().filter(|name| *name != "_");
            locals.extend(names.map(|name| (name.clone(), value.clone())));
            visit_statements(body, locals, of, visit);
            locals.truncate(mark);
        }
    }
    locals.truncate(scope);
}

#[derive(Default)]
struct ClockCall<'a> {
    args: &'a [Expr],
    scope: Vec<(&'a str, &'a Node)>,
}

impl ClockCall<'_> {
    fn argument_kinds(&self, clock: &Clock<'_>, arity: usize) -> Vec<Kinds> {
        let mut locals = Vec::new();
        for &(name, node) in &self.scope {
            let kinds = match node {
                Node::Let { value, .. } | Node::Match { subject: value, .. } => {
                    clock.kinds(value, &locals, 4)
                }
                Node::Each { var, list, .. } if var == name => clock.kinds(list, &locals, 4),
                Node::Each { .. } => CONST,
                _ => UNSEEN,
            };
            locals.push((name.to_owned(), kinds));
        }
        (0..arity)
            .map(|i| {
                self.args
                    .get(i)
                    .map_or(UNSEEN, |arg| clock.kinds(arg, &locals, 4))
            })
            .collect()
    }
}

fn collect_action_call_args<'a>(
    nodes: &'a [Node],
    scope: &mut Vec<(&'a str, &'a Node)>,
    once: &mut Once<Vec<(&'a str, *const Node)>>,
    out: &mut BTreeMap<&'a str, Vec<ClockCall<'a>>>,
) {
    let around = || scope.iter().map(|&(name, node)| (name, node as *const _));
    if !once.first(nodes, || around().collect()) {
        return;
    }
    for node in nodes {
        if let Node::Element { attrs, .. } = node {
            for attr in attrs
                .iter()
                .filter(|a| contract_types::is_handler(&a.name, &a.value))
            {
                let action = contract_syntax::switched_handler(&attr.name, &attr.value).0;
                let (name, args) = match action {
                    Expr::Ident(name, _) => (name, &[][..]),
                    Expr::Call(name, args, _) => (name, args.as_slice()),
                    _ => continue,
                };
                out.entry(name).or_default().push(ClockCall {
                    args,
                    scope: if args.is_empty() {
                        Vec::new()
                    } else {
                        scope.clone()
                    },
                });
            }
        }
        for (list, binds) in node.scoped_child_lists() {
            let parent = scope.len();
            scope.extend(binds.iter().map(|name| (name, node)));
            collect_action_call_args(list, scope, once, out);
            scope.truncate(parent);
        }
    }
}

fn visit_clock_entries(
    clock: &Clock<'_>,
    entries: &[(&contract_syntax::Action, &[ClockCall<'_>])],
    mut visit: impl FnMut(&Stmt, &[(String, Kinds)]),
) {
    for &(action, bindings) in entries {
        let mut seen = BTreeSet::new();
        for binding in bindings {
            let kinds = binding.argument_kinds(clock, action.params.len());
            if bindings.len() > 1 && !seen.insert(kinds.clone()) {
                continue;
            }
            let mut locals = action
                .params
                .iter()
                .zip(kinds)
                .map(|(param, kinds)| (param.name.clone(), kinds))
                .collect();
            visit_clock_statements(clock, &action.body, &mut locals, &mut visit);
        }
    }
}

fn visit_send_argument(file: &contract_syntax::File, arg: &Expr, visit: &mut impl FnMut(&Expr)) {
    let inner = match arg {
        Expr::Some(value, _) => value.as_ref(),
        _ => arg,
    };
    match inner {
        Expr::Call(name, fields, _) if crate::shape_types::is_module_call(file, name) => {
            for field in fields {
                let value = match field {
                    Expr::NamedArg(_, value, _) => value.as_ref(),
                    _ => field,
                };
                visit_send_argument(file, value, visit);
            }
        }
        _ => visit(arg),
    }
}

/// `type-performance-now-persisted`: a value made from `performanceNow()`
/// without `epochAtZero` added, given to a source by a `send` or kept in a
/// persisted state (LLP 1116 D6, D5).
/// `performanceNow()` counts from 0 at each launch, so a start mark a
/// source keeps reads as a time before the next launch began (stopwatch:
/// laps of `0-5:0-41`). A span, one reading less another (or less an
/// anchor the compiler cannot see, sample's `transport.anchorAt`), is kept as
/// it is.
pub(super) fn performance_now(
    root: &Component,
    file: &contract_syntax::File,
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    if root.persist.is_empty() && root.mutations.is_empty() {
        return;
    }
    const ID: &str = "type-performance-now-persisted";
    // Stable ranking keeps earlier findings at the same priority. Later passes
    // can only reduce the room available for a clock warning.
    if out.len() >= MAX_WARNINGS {
        let rank = crate::warning_rank::rank(ID, "");
        let causes: BTreeSet<_> = out
            .iter()
            .filter(|w| crate::warning_rank::rank(w.id, &w.message) <= rank)
            .map(|w| (w.id, &w.message))
            .collect();
        if causes.len() >= MAX_WARNINGS {
            return;
        }
    }
    // Every state and derive starts unresolved (no kinds), so what reads one
    // waits for it: a derive of the origin read before it resolves gives
    // nothing, not a guess it keeps.
    let names = root.states.iter().chain(&root.derives);
    let mut clock = Clock {
        fns: &file.fns,
        names: names.map(|b| (b.name.clone(), 0)).collect(),
    };
    // What each grows to, round by round, from what is assigned to it, until
    // nothing more is added: every step is monotone (`arith`), so the rounds
    // end, at most five kinds a name. An assigned state's initial number is
    // its placeholder (`state start = 0`), only a reading there counting,
    // unless an assignment computes the state from itself, whose first run
    // reads that number; one never assigned is its initial value.
    let mut targets = BTreeSet::new();
    let mut selfish = BTreeSet::new();
    let mut inlined = BTreeSet::new();
    for action in &root.actions {
        visit_clock_statements(
            &clock,
            &action.body,
            &mut Vec::new(),
            &mut |stmt, _| match stmt {
                Stmt::Assign { target, expr, .. } => {
                    targets.insert(target.clone());
                    let mut read = Vec::new();
                    screens::idents(expr, &mut read);
                    if read.contains(target) {
                        selfish.insert(target.clone());
                    }
                }
                Stmt::Call { action, .. } => {
                    inlined.insert(action.clone());
                }
                _ => {}
            },
        );
    }

    let mut sites = BTreeMap::new();
    collect_action_call_args(
        &root.view,
        &mut Vec::new(),
        &mut Once::new(repeats),
        &mut sites,
    );
    let host_actions = root.tools.iter().map(|tool| tool.action.0.as_str()).chain(
        file.modules
            .iter()
            .filter_map(|module| module.handler.as_deref()),
    );
    for name in host_actions {
        sites.entry(name).or_default().push(ClockCall::default());
    }
    // A statement call already contains its callee's body and parameter bindings.
    // Check a separate body for each external binding, keeping its arguments together.
    let unbound = &[ClockCall::default()][..];
    let mut entries = Vec::new();
    for action in &root.actions {
        let bindings = if action.params.is_empty() {
            unbound
        } else if let Some(args) = sites.get(action.name.as_str()) {
            args.as_slice()
        } else if inlined.contains(&action.name) {
            continue;
        } else {
            unbound
        };
        entries.push((action, bindings));
    }
    let rounds = (clock.names.len() + 1) * ALL.len();
    for _ in 0..rounds {
        let mut names = clock.names.clone();
        for s in &root.states {
            let placeholder = targets.contains(&s.name) && !selfish.contains(&s.name);
            let kept = if placeholder { TIME } else { !0 };
            *names.entry(s.name.clone()).or_default() |= clock.kinds(&s.expr, &[], 4) & kept;
        }
        for d in &root.derives {
            *names.entry(d.name.clone()).or_default() |= clock.kinds(&d.expr, &[], 4);
        }
        visit_clock_entries(&clock, &entries, |stmt, locals| {
            if let Stmt::Assign { target, expr, .. } = stmt {
                *names.entry(target.clone()).or_default() |= clock.kinds(expr, locals, 4);
            }
        });
        if names == clock.names {
            break;
        }
        clock.names = names;
    }
    let mut found = Vec::new();
    visit_clock_entries(&clock, &entries, |stmt, locals| {
        if let Stmt::Send { source, args, .. } = stmt {
            for arg in args {
                visit_send_argument(file, arg, &mut |value| {
                    if clock.mark(value, locals, 4) {
                        found.push((value.span(), source.clone()));
                    }
                });
            }
        }
    });
    // A persisted state outlives the launch as a source's copy does (D5).
    for s in root.states.iter().filter(|s| root.persists(&s.name)) {
        if clock.names.get(&s.name).is_some_and(|k| k & TIME != 0) {
            out.push(LowerError {
                id: ID,
                message: format!(
                    "the persisted state `{}` holds a time computed from `performanceNow()`, the milliseconds since this launch, which start again at 0 on every launch, so the kept value is wrong after a relaunch. Keep the wall-clock time, `time.epochAtZero + performanceNow()` (with `resource time = exactTime() as shape T` and `epochAtZero: number` in `T`), or a duration, `performanceNow() - start` (`contract vocab timer-that-survives-relaunch`)",
                    contract_syntax::scope::shown_state(&s.name)
                ),
                span: s.span,
            });
        }
    }
    // An action called from another is in both bodies: once per argument.
    let mut seen = BTreeSet::new();
    for (span, source) in found {
        if !seen.insert(span) {
            continue;
        }
        out.push(LowerError {
            id: ID,
            message: format!(
                "this argument to `{source}` is computed from `performanceNow()`, the milliseconds since this launch, which start again at 0 on every launch, so a time the source keeps is wrong after a relaunch. Send the wall-clock time, `time.epochAtZero + performanceNow()` (with `resource time = exactTime() as shape T` and `epochAtZero: number` in `T`), or a duration, `performanceNow() - start` (docs/contract-grammar.md, `performanceNow()`)"
            ),
            span,
        });
    }
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;
