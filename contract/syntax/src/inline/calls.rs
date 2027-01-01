//! Action composition (LLP 1089): an action calls an action of its own
//! component, an `action` prop or an injected action, as a statement, where
//! any statement may stand. A host command keeps its name (D1). A call is
//! its callee's statements expanded in place (D2): one commit, every
//! statement reading the state as the action found it, the writes landing
//! in statement order. LLP 1017 §11's tail call is one case of it.
//!
//! Expansion runs in three steps:
//!
//! 1. [`expand_file`], before any component is checked: a call of the same
//!    component becomes a [`Stmt::Call`] holding the callee's statements,
//!    each in its own component's scope (D7). Its parameters are `let`s of
//!    the call's arguments; every name the callee binds is renamed apart.
//! 2. [`resolve`], after lifting: a prop or inject call, which lifting marked
//!    with the action the prop or the `provide` named ([`MARK`]), becomes the
//!    same, the owner's lifted statements run in the owner's scope.
//! 3. [`hygiene`], after the type pass: a caller's own parameters and
//!    binders are renamed apart, so no callee's read of the component's
//!    names is captured by one of them where lowering puts the callee.
//!    The type pass reads the authored names first, so its refusals of a
//!    `let` speak in them.
//!
//! A call's body is closed over its caller's names: only the arguments,
//! and the parameters' `let`s that bind them, are the caller's expressions.
//! Cycles are refused (D4), and so is expansion past [`WORK`], before it
//! copies any body. Lowering stores the body of some calls once. It counts
//! what each action still holds against [`LIMIT`] ([`oversized`]).

use super::subst::{subst_command_arg, subst_expr, subst_outcome_subject, subst_stmts, Subst};
use crate::ast::{Action, BinOp, Component, Expr, File, ShapeDecl, Stmt, NOOP};
use crate::parser::SyntaxError;
use crate::{Span, HOST_COMMANDS};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

/// A prop or inject call between lifting and [`resolve`]: the action the
/// prop named, after this prefix (`@` cannot begin an authored name), on a
/// [`Stmt::Call`] with no body yet.
pub const MARK: &str = "@call:";

/// The independent bounds on the statements and generated bindings that one
/// action holds in the plan (LLP 1268.000).
pub const LIMIT: usize = 1024;

/// The bound on what the analyses read: the actions of one pass that expand
/// past [`LIMIT`] hold at most this many statements, and as many bindings,
/// together. After lifting, each use of a component has its own actions. Each link of a chain past [`LIMIT`] counts, so this also bounds
/// how deep calls nest.
pub const WORK: usize = 16 * LIMIT;

/// The prefix of a lifted action's capture parameters (`inline.rs`).
const CAPTURE: &str = "@capture:";

/// What a body holds (LLP 1268.000). The lifted pass can start with local
/// calls already expanded, whose leading locals are their parameters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    /// Authored statements, each call one of them.
    pub statements: usize,
    /// Generated parameter bindings, without the captures of a lifted action:
    /// each only names a value that the caller already has.
    pub bindings: usize,
}

impl Cost {
    /// Whether one action may hold this much.
    pub fn fits(self) -> bool {
        self.statements <= LIMIT && self.bindings <= LIMIT
    }

    /// Add `body`. `visit` sees every call and returns whether it accounts
    /// for the callee's statements itself.
    fn charge(&mut self, body: &[Stmt], visit: &mut impl FnMut(&Stmt) -> bool) {
        self.statements += body.len();
        for stmt in body {
            match stmt {
                Stmt::If {
                    then, otherwise, ..
                } => {
                    self.charge(then, visit);
                    self.charge(otherwise, visit);
                }
                Stmt::Match { some, none, .. } => {
                    self.charge(&some.1, visit);
                    self.charge(none, visit);
                }
                Stmt::MatchArms { arms, .. } => {
                    for arm in arms {
                        self.charge(&arm.body, visit);
                    }
                }
                Stmt::Command { .. } => {
                    visit(stmt);
                }
                Stmt::Call { args, body, .. } if !visit(stmt) => {
                    let params = args.len().min(body.len());
                    self.bindings += authored(&body[..params]);
                    self.charge(&body[params..], visit);
                }
                _ => {}
            }
        }
    }
}

/// How many of a call's parameter bindings `params` are not captures.
pub fn authored(params: &[Stmt]) -> usize {
    params.len() - params.iter().filter(|s| binds_capture(s)).count()
}

/// Whether `stmt` binds a capture of a lifted action.
pub fn binds_capture(stmt: &Stmt) -> bool {
    matches!(stmt, Stmt::Let { name, .. } if name.starts_with(CAPTURE))
}

/// Whether the lifted `action` fits in a component compiled once. That body
/// copies the actions of its own component and calls those that props name.
/// If not, each use expands. A use that needs a frame, as one with `key=` does,
/// cannot, and lowering refuses the action.
pub fn fits_once(action: &Action) -> bool {
    let instance = |name: &str| name.rfind('#').map(|at| name[at..].to_owned());
    let own = instance(&action.name);
    let (mut cost, mut copies) = (Cost::default(), false);
    cost.charge(&action.body, &mut |stmt| {
        let own = matches!(stmt, Stmt::Call { action, .. } if instance(action) == own);
        copies |= own;
        !own
    });
    !copies || cost.fits()
}

/// What `body` holds with every call expanded.
pub fn cost(body: &[Stmt]) -> Cost {
    let mut cost = Cost::default();
    cost.charge(body, &mut |_| false);
    cost
}

/// Whether `body` calls an action. Only then does [`LIMIT`] apply.
pub fn has_call(body: &[Stmt]) -> bool {
    any_call(body, &mut |s| matches!(s, Stmt::Call { .. }))
}

/// What the branches of `body` hold in their arms, along its [`straight_line`].
pub fn arms(body: &[Stmt]) -> Cost {
    let mut cost = Cost::default();
    for stmt in straight_line(body) {
        if let Stmt::If {
            then, otherwise, ..
        } = stmt
        {
            cost.charge(then, &mut |_| false);
            cost.charge(otherwise, &mut |_| false);
        }
    }
    cost
}

/// The authored parameter bindings of the calls that [`straight_line`] opens in `body`.
pub fn straight_bindings(body: &[Stmt]) -> usize {
    body.iter()
        .map(|stmt| match stmt {
            Stmt::Call { args, body, .. } => {
                authored(&body[..args.len().min(body.len())]) + straight_bindings(body)
            }
            _ => 0,
        })
        .sum()
}

/// The statements executed in sequence after hygiene, including each
/// call's argument bindings. A branch stays intact and owns its arms.
pub fn straight_line(body: &[Stmt]) -> impl Iterator<Item = &Stmt> {
    let mut rest = body.iter();
    let mut callers = Vec::new();
    std::iter::from_fn(move || loop {
        match rest.next() {
            Some(Stmt::Call { body, .. }) => {
                callers.push(std::mem::replace(&mut rest, body.iter()));
            }
            Some(stmt) => return Some(stmt),
            None => rest = callers.pop()?,
        }
    })
}

/// The base and overrides in `slot = slot with { … }` when the base names the assigned slot.
pub fn self_update<'a>(
    target: &str,
    expr: &'a Expr,
    is_slot: impl FnOnce(&str) -> bool,
) -> Option<(&'a Expr, &'a [Expr])> {
    let Expr::RecordUpdate { base, fields, .. } = expr else {
        return None;
    };
    matches!(base.as_ref(), Expr::Ident(n, _) if n == target && is_slot(n))
        .then_some((base, fields))
}

/// A branch that always edits the same field can choose its value instead.
/// Keep each arm's arguments and locals inside that arm of the expression.
pub fn field_choice(stmt: &Stmt, is_slot: impl Fn(&str) -> bool) -> Option<Stmt> {
    let Stmt::If {
        cond,
        then,
        otherwise,
        span,
    } = stmt
    else {
        return None;
    };
    if then.is_empty() || otherwise.is_empty() {
        return None;
    }
    let arm = |body: &[Stmt]| {
        let mut locals = Vec::new();
        let mut steps = straight_line(body);
        while let Some(step) = steps.next() {
            match step {
                Stmt::Let { name, expr, span } if locals.len() < crate::parser::MAX_TREE_DEPTH => {
                    locals.push((name, expr, *span));
                }
                Stmt::Assign { target, expr, .. } if steps.next().is_none() => {
                    let (base, [Expr::NamedArg(key, value, site)]) =
                        self_update(target, expr, &is_slot)?
                    else {
                        return None;
                    };
                    let mut value = value.clone();
                    for (name, init, span) in locals.into_iter().rev() {
                        value = Box::new(Expr::Let {
                            name: name.clone(),
                            value: Box::new(init.clone()),
                            body: value,
                            span,
                        });
                    }
                    return Some((
                        target.clone(),
                        base.clone(),
                        expr.span(),
                        key.clone(),
                        value,
                        *site,
                    ));
                }
                _ => return None,
            }
        }
        None
    };
    let (target, base, update, key, yes, site) = arm(then)?;
    let (other, _, _, field, no, _) = arm(otherwise)?;
    if target != other || key != field {
        return None;
    }
    let choice = Expr::Ternary(Box::new(cond.clone()), yes, no, *span);
    Some(Stmt::Assign {
        target,
        expr: Expr::RecordUpdate {
            base: Box::new(base),
            fields: vec![Expr::NamedArg(key, Box::new(choice), site)].into(),
            span: update,
        },
        span: *span,
    })
}

/// Every statement node in `body`, including generated argument bindings.
pub fn size(body: &[Stmt]) -> usize {
    let cost = cost(body);
    cost.statements + cost.bindings
}

/// A statement `name(…)` whose name is both a host command and an action,
/// an `action` prop or an injected action of the component it is written
/// in (LLP 1089 D1). It is refused at every
/// statement position, whatever its arguments, in a same-named action too:
/// a host command added later must never silently take a call over.
/// Declaring or binding such a name stays legal.
#[derive(Debug, Clone, PartialEq)]
pub struct Ambiguous {
    /// The call statement.
    pub span: Span,
    /// The name it calls.
    pub name: String,
    /// `action`, `action prop` or `injected action`.
    pub what: &'static str,
    /// The component it is written in.
    pub owner: String,
    /// Where that component declares the name.
    pub declared: Span,
}

impl Ambiguous {
    /// The refusal's id.
    pub const ID: &'static str = "syntax-call-ambiguous";

    /// What the refusal says.
    pub fn message(&self) -> String {
        let (name, owner, what) = (&self.name, &self.owner, self.what);
        let rename = match what {
            "action" => "Rename the action and update its bindings",
            "action prop" => "Rename the prop and update its bindings",
            _ => "Rename the inject and the `provide` that fills it",
        };
        format!(
            "`{name}()` names both a host command and {what} `{owner}.{name}`. {rename}. Call the renamed {what} to invoke it; keep `{name}()` to invoke the host command"
        )
    }
}

/// Every ambiguous call statement in `file`'s actions, each checked against
/// the component it is written in, before any expansion or lifting.
pub fn ambiguous(file: &File) -> Vec<Ambiguous> {
    fn walk(body: &[Stmt], c: &Component, shapes: &[ShapeDecl], out: &mut Vec<Ambiguous>) {
        for s in body {
            match s {
                Stmt::Command { name, span, .. } if HOST_COMMANDS.contains(&name.as_str()) => {
                    // The primitive `action`, not a shape the file names so.
                    let action = |p: &&crate::ast::Param| {
                        p.name == *name
                            && p.ty.as_ref().is_some_and(|ty| {
                                matches!(ty, crate::TypeExpr::Action(Some(_), _))
                                    || (super::is_action(ty)
                                        && !shapes.iter().any(|s| s.name == "action"))
                            })
                    };
                    let found = c
                        .actions
                        .iter()
                        .find(|a| a.name == *name)
                        .map(|a| ("action", a.span))
                        .or_else(|| c.props.iter().find(action).map(|p| ("action prop", p.span)))
                        .or_else(|| {
                            c.injects
                                .iter()
                                .find(action)
                                .map(|p| ("injected action", p.span))
                        });
                    if let Some((what, declared)) = found {
                        out.push(Ambiguous {
                            span: *span,
                            name: name.clone(),
                            what,
                            owner: c.name.clone(),
                            declared,
                        });
                    }
                }
                Stmt::If {
                    then, otherwise, ..
                } => {
                    walk(then, c, shapes, out);
                    walk(otherwise, c, shapes, out);
                }
                Stmt::Match { some, none, .. } => {
                    walk(&some.1, c, shapes, out);
                    walk(none, c, shapes, out);
                }
                Stmt::MatchArms { arms, .. } => {
                    for arm in arms {
                        walk(&arm.body, c, shapes, out);
                    }
                }
                Stmt::Call { body, .. } => walk(body, c, shapes, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for c in file.components.iter().chain(file.stores()) {
        for a in &c.actions {
            walk(&a.body, c, &file.shapes, &mut out);
        }
    }
    out
}

/// Whether a statement `name(…)` in `c`'s actions calls one of them.
fn calls_own(c: &Component, name: &str) -> bool {
    !HOST_COMMANDS.contains(&name) && c.actions.iter().any(|a| a.name == name)
}

/// Whether any statement of `body`, in a call's body too, is a call `want`
/// accepts.
fn any_call(body: &[Stmt], want: &mut dyn FnMut(&Stmt) -> bool) -> bool {
    body.iter().any(|s| {
        want(s)
            || match s {
                Stmt::If {
                    then, otherwise, ..
                } => any_call(then, want) || any_call(otherwise, want),
                Stmt::Match { some, none, .. } => any_call(&some.1, want) || any_call(none, want),
                Stmt::MatchArms { arms, .. } => arms.iter().any(|arm| any_call(&arm.body, want)),
                Stmt::Call { body, .. } => any_call(body, want),
                _ => false,
            }
    })
}

/// A frame dispatches each action prop separately. Keep the caller inline
/// if different calls can supply fields of one record store.
pub fn joins_record_edits(action: &Action) -> bool {
    fn walk<'a>(body: &'a [Stmt], call: Option<Span>, first: &mut BTreeMap<&'a str, Span>) -> bool {
        let arm = |body| walk(body, call, &mut BTreeMap::new());
        body.iter().any(|stmt| match stmt {
            Stmt::Call { body, span, .. } => walk(body, call.or(Some(*span)), first),
            Stmt::Assign { target, expr, .. } => call.is_some_and(|site| {
                self_update(target, expr, |_| true).is_some()
                    && *first.entry(target).or_insert(site) != site
            }),
            // A field choice contributes one edit to this block. Either arm
            // represents it. All other arms merge only within their own block.
            Stmt::If { then, .. } if field_choice(stmt, |_| true).is_some() => {
                walk(then, call, first)
            }
            Stmt::If {
                then, otherwise, ..
            } => arm(then) || arm(otherwise),
            Stmt::Match { some, none, .. } => arm(&some.1) || arm(none),
            Stmt::MatchArms { arms, .. } => arms.iter().any(|a| arm(&a.body)),
            _ => false,
        })
    }
    walk(&action.body, None, &mut BTreeMap::new())
}

/// The file with every `forget` and same-component call expanded, each component's
/// in its own scope, and what could not be. Running it again changes nothing.
pub fn expand_file(file: &File) -> (Cow<'_, File>, Vec<SyntaxError>) {
    match super::forget::expand(file) {
        Err(refused) => (Cow::Borrowed(file), refused),
        Ok(None) => expand_calls(file),
        Ok(Some(written)) => {
            let (out, errors) = expand_calls(&written);
            (Cow::Owned(out.into_owned()), errors)
        }
    }
}

fn expand_calls(file: &File) -> (Cow<'_, File>, Vec<SyntaxError>) {
    let mut checked = Vec::new();
    let records = std::cell::LazyCell::new(|| super::record_constructors(file));
    for (ci, c) in file.components.iter().enumerate() {
        let mut own = |s: &Stmt| matches!(s, Stmt::Command { name, .. } if calls_own(c, name));
        if c.actions.iter().any(|a| any_call(&a.body, &mut own)) {
            match Cx::checked(&c.actions, Calls::Local, file, &records) {
                Ok(cx) => checked.push((ci, cx)),
                Err(error) => return (Cow::Borrowed(file), vec![error]),
            }
        }
    }
    let mut out = Cow::Borrowed(file);
    let mut errors = Vec::new();
    for (ci, mut cx) in checked {
        for (ai, body) in cx.expand() {
            out.to_mut().components[ci].actions[ai].body = body;
        }
        errors.extend(cx.errors);
    }
    dedup(&mut errors);
    (out, errors)
}

/// Resolve every marked prop and inject call in the lifted `actions`, in
/// place: the owner's statements, run where the call stands. Then hold all
/// lifted actions to [`WORK`], since every use of a component adds its own.
pub(super) fn resolve(
    actions: &mut [Action],
    records: &BTreeSet<String>,
    file: &File,
    curried_args: &mut BTreeMap<String, (Expr, super::Owner)>,
    errors: &mut Vec<SyntaxError>,
) {
    let mut marked = |s: &Stmt| matches!(s, Stmt::Call { action, .. } if action.starts_with(MARK));
    if actions.iter().any(|a| any_call(&a.body, &mut marked)) {
        resolve_marked(actions, records, file, curried_args, errors);
    } else {
        curried_args.clear();
    }
    let large = |a: &Action| !cost(&a.body).fits() && has_call(&a.body);
    if errors.is_empty() && actions.iter().any(large) {
        errors.extend(Cx::checked(actions, Calls::Expanded, file, records).err());
    }
}

fn resolve_marked(
    actions: &mut [Action],
    records: &BTreeSet<String>,
    file: &File,
    curried_args: &mut BTreeMap<String, (Expr, super::Owner)>,
    errors: &mut Vec<SyntaxError>,
) {
    let mut cx = match Cx::checked(actions, Calls::Marked, file, records) {
        Ok(cx) => cx,
        Err(error) => {
            errors.push(error);
            return;
        }
    };
    let bodies: Vec<_> = cx.expand().collect();
    curried_args.retain(|name, _| cx.curried_args.contains(name));
    dedup(&mut cx.errors);
    errors.extend(cx.errors);
    for (ai, body) in bodies {
        actions[ai].body = body;
    }
}

/// The refusal of the expanded action at `root`, which holds more than
/// [`LIMIT`] after lowering stored the bodies of the calls `shared` accepts once.
/// `None` if the calls and statements of the source do not explain the excess.
pub fn oversized(
    actions: &[Action],
    root: usize,
    shared: impl Fn(&Stmt) -> bool,
) -> Option<SyntaxError> {
    let records = BTreeSet::new();
    let mut cx = Cx::new(actions, Calls::Expanded, &records);
    let mut stored = BTreeSet::new();
    for action in actions {
        let mut budget = Budget::default();
        budget.cost.charge(&action.body, &mut |stmt| {
            let call = cx.edge(&mut budget.calls, stmt);
            if call && shared(stmt) {
                stored.extend(budget.calls.last().map(|&(i, _)| i));
            }
            call
        });
        cx.budgets.push(budget);
    }
    for i in stored {
        cx.budgets[i].stored = true;
    }
    cx.check_sizes(root..root + 1, LIMIT).err()
}

/// Rename every caller's own parameters and binders apart (`name@c{k}`,
/// `name@b{k}`; expansion's are `@s`/`@v` and `@t`/`@u`), the arguments and the parameters' `let`s of its calls with
/// them. A callee reads the component's names in the caller's block, where
/// lowering puts it; renamed, no parameter, `let` or `match` binding of the
/// caller spells one of them.
///
/// `k` is drawn as LLP 1017 §11's tail call drew it, a caller's statements
/// and then each callee's, so a plan built before calls existed keeps its
/// parameters' names, and its bytes (LLP 1089 D8).
pub fn hygiene(actions: &mut [Action], records: &BTreeSet<String>) {
    let mut fresh = 0;
    for action in actions.iter_mut() {
        let (locals, calls) = name_counts(&action.body);
        if calls == 0 {
            continue;
        }
        fresh += 1;
        let k = fresh;
        let mut map = BTreeMap::new();
        for p in action.params.iter_mut().filter(|p| !p.name.contains('@')) {
            let renamed = format!("{}@c{k}", p.name);
            map.insert(p.name.clone(), Expr::Ident(renamed.clone(), p.span));
            p.name = renamed;
        }
        if !map.is_empty() {
            action.body = subst_stmts(
                &action.body,
                &mut Subst::values(&map, records),
                &BTreeMap::new(),
            );
        }
        if locals != 0 {
            apart(&mut action.body, 'b', records, &mut fresh, BTreeMap::new());
        }
        fresh += calls;
    }
}

/// Count the caller's local bindings and the names its calls draw (LLP 1017 §11).
/// Even a caller with nothing to rename advances the counter for later actions.
fn name_counts(body: &[Stmt]) -> (u32, u32) {
    let (mut locals, mut calls) = (0, 0);
    let mut stack: Vec<(&[Stmt], bool)> = Vec::new();
    let mut next = Some((body, false));
    while let Some((block, nested)) = next {
        for stmt in block {
            let names = if nested { &mut calls } else { &mut locals };
            match stmt {
                Stmt::Let { .. } => *names += 1,
                Stmt::If {
                    then, otherwise, ..
                } => {
                    stack.push((then, nested));
                    stack.push((otherwise, nested));
                }
                Stmt::Match { some, none, .. } => {
                    *names += 1;
                    stack.push((&some.1, nested));
                    stack.push((none, nested));
                }
                Stmt::MatchArms { arms, .. } => {
                    for arm in arms {
                        *names += arm.pattern.bindings().len() as u32;
                        stack.push((&arm.body, nested));
                    }
                }
                Stmt::Call { args, body, .. } => {
                    // One name for the call's parameters. Skip their leading `let`s.
                    calls += 1;
                    stack.push((&body[args.len().min(body.len())..], true));
                }
                _ => {}
            }
        }
        next = stack.pop();
    }
    (locals, calls)
}

/// Every `let` and `match` binding in `body` renamed to a name no author
/// can write, its reads with it; a call's body is its own and is left as it
/// is, its arguments and parameters' `let`s renamed with the rest.
fn apart(
    body: &mut [Stmt],
    tag: char,
    records: &BTreeSet<String>,
    fresh: &mut u32,
    mut env: BTreeMap<String, String>,
) {
    fn bind(name: &mut String, tag: char, fresh: &mut u32, env: &mut BTreeMap<String, String>) {
        *fresh += 1;
        let renamed = format!("{name}@{tag}{fresh}");
        let original = std::mem::replace(name, renamed.clone());
        env.insert(original, renamed);
    }

    for stmt in body {
        let mut subst = Subst::values(&env, records);
        let mut apply = |expr: &mut Expr| {
            if !env.is_empty() {
                *expr = subst_expr(expr, &mut subst);
            }
        };
        match stmt {
            Stmt::Let { name, expr, .. } => {
                apply(expr);
                bind(name, tag, fresh, &mut env);
            }
            Stmt::Assign { expr, .. } => apply(expr),
            Stmt::Command { args, .. } => {
                for arg in args.iter_mut().filter(|_| !env.is_empty()) {
                    *arg = subst_command_arg(arg, &mut subst, &BTreeMap::new());
                }
            }
            Stmt::Send { args, key, .. } => args.iter_mut().chain(key).for_each(apply),
            Stmt::Refresh { target, .. }
            | Stmt::More { target, .. }
            | Stmt::Retry { target, .. } => {
                if let Some(renamed) = env.get(target) {
                    target.clone_from(renamed);
                }
                if let Stmt::Refresh { visit, .. } | Stmt::Retry { visit, .. } = stmt {
                    visit.iter_mut().for_each(apply);
                }
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                apply(cond);
                apart(then, tag, records, fresh, env.clone());
                apart(otherwise, tag, records, fresh, env.clone());
            }
            Stmt::Match {
                subject,
                some,
                none,
                ..
            } => {
                apply(subject);
                let mut some_env = env.clone();
                bind(&mut some.0, tag, fresh, &mut some_env);
                apart(&mut some.1, tag, records, fresh, some_env);
                apart(none, tag, records, fresh, env.clone());
            }
            Stmt::MatchArms {
                subject,
                outcome,
                arms,
                ..
            } => {
                apply(subject);
                if !env.is_empty() {
                    if let Some(outcome) = outcome {
                        *outcome = subst_outcome_subject(outcome, &mut subst);
                    }
                }
                for arm in arms {
                    let mut arm_env = env.clone();
                    if let crate::ast::MatchPattern::Variant { bindings, .. } = &mut arm.pattern {
                        for name in bindings.iter_mut().filter(|name| *name != "_") {
                            bind(name, tag, fresh, &mut arm_env);
                        }
                    }
                    apart(&mut arm.body, tag, records, fresh, arm_env);
                }
            }
            Stmt::Call { args, body, .. } => {
                for param in body.iter_mut().take(args.len()) {
                    if let Stmt::Let { expr, .. } = param {
                        apply(expr);
                    }
                }
                args.iter_mut().for_each(apply);
            }
        }
    }
}

/// Keep one refusal per source site, even if several callers reach it.
fn dedup(errors: &mut Vec<SyntaxError>) {
    let mut seen = BTreeSet::new();
    errors.retain(|e| seen.insert((e.span, e.id, e.message.clone())));
}

#[derive(Default)]
struct Budget {
    expand: bool,
    /// Whether lowering stores the body once, so that callers do not hold it.
    stored: bool,
    cost: Cost,
    calls: Vec<(usize, Span)>,
    write: Option<Span>,
}

/// The calls that a pass follows.
#[derive(Clone, Copy, PartialEq)]
enum Calls {
    /// Step 1: those of the same component.
    Local,
    /// Step 2: those lifting marked.
    Marked,
    /// After both: those with a body.
    Expanded,
}

struct Cx<'a> {
    actions: &'a [Action],
    named: BTreeMap<&'a str, usize>,
    budgets: Vec<Budget>,
    calls: Calls,
    records: &'a BTreeSet<String>,
    tags: (char, char),
    fresh: u32,
    errors: Vec<SyntaxError>,
    curried_args: BTreeSet<String>,
}

impl<'a> Cx<'a> {
    fn new(actions: &'a [Action], calls: Calls, records: &'a BTreeSet<String>) -> Self {
        let mut named = BTreeMap::new();
        for (i, action) in actions.iter().enumerate() {
            // As in name lookup, keep the first declaration on a duplicate.
            named.entry(action.name.as_str()).or_insert(i);
        }
        Self {
            actions,
            named,
            budgets: Vec::with_capacity(actions.len()),
            calls,
            records,
            tags: if calls == Calls::Local {
                ('s', 'v')
            } else {
                ('t', 'u')
            },
            fresh: 0,
            errors: Vec::new(),
            curried_args: BTreeSet::new(),
        }
    }

    fn checked(
        actions: &'a [Action],
        calls: Calls,
        file: &File,
        records: &'a BTreeSet<String>,
    ) -> Result<Self, SyntaxError> {
        let mut cx = Self::new(actions, calls, records);
        let collections = file.names.collections.as_ref();
        for action in actions {
            let mut budget = Budget::default();
            budget.cost.charge(&action.body, &mut |stmt| {
                if let Stmt::Command { span, .. } = stmt {
                    if collections.is_some_and(|c| c.writes.contains_key(span)) {
                        budget.write.get_or_insert(*span);
                    }
                }
                let call = cx.target(stmt).is_some();
                budget.expand |= call;
                cx.edge(&mut budget.calls, stmt);
                call
            });
            cx.budgets.push(budget);
        }
        cx.check_sizes(0..actions.len(), WORK)?;
        Ok(cx)
    }

    /// Record the callee of `stmt` in `calls`, and return whether it has one.
    fn edge(&self, calls: &mut Vec<(usize, Span)>, stmt: &Stmt) -> bool {
        let callee = self.target(stmt).and_then(|(target, arity)| {
            let i = *self.named.get(target)?;
            // The type pass refuses bad arity. It contributes no body.
            (self.actions[i].params.len() == arity).then_some(i)
        });
        calls.extend(callee.map(|i| (i, stmt.span())));
        callee.is_some()
    }

    fn target<'s>(&self, stmt: &'s Stmt) -> Option<(&'s str, usize)> {
        match stmt {
            Stmt::Command { name, args, .. } if self.calls_local(name) => Some((name, args.len())),
            Stmt::Call { action, args, .. } => {
                let target = match self.calls {
                    Calls::Expanded => action,
                    _ => action.strip_prefix(MARK)?,
                };
                Some((target, args.len()))
            }
            _ => None,
        }
    }

    fn calls_local(&self, name: &str) -> bool {
        self.calls == Calls::Local
            && !HOST_COMMANDS.contains(&name)
            && self.named.contains_key(name)
    }

    /// Finish each callee once, then add its full cost at every site. An
    /// unchecked chain can be much deeper than the compiler's stack. The
    /// `roots` past [`LIMIT`] may hold `most` together.
    fn check_sizes(
        &mut self,
        roots: std::ops::Range<usize>,
        most: usize,
    ) -> Result<(), SyntaxError> {
        #[derive(Clone, Copy)]
        enum Visit {
            New,
            Active,
            Done,
        }
        let mut visits = vec![Visit::New; self.actions.len()];
        let mut stack = Vec::new();
        let mut held = Cost::default();
        for root in roots {
            if !matches!(visits[root], Visit::Done) {
                stack.push((root, 0));
            }
            while let Some((i, next)) = stack.last_mut() {
                let i = *i;
                visits[i] = Visit::Active;
                let Some(&(j, span)) = self.budgets[i].calls.get(*next) else {
                    visits[i] = Visit::Done;
                    stack.pop();
                    continue;
                };
                match visits[j] {
                    Visit::New => {
                        stack.push((j, 0));
                        continue;
                    }
                    Visit::Active => return Err(self.cycle(&stack, j, span)),
                    Visit::Done => {}
                }
                *next += 1;
                let child = self.added(j);
                let cost = &mut self.budgets[i].cost;
                cost.statements = cost.statements.saturating_add(child.statements);
                cost.bindings = cost.bindings.saturating_add(child.bindings);
            }
            // The bounds are on what calls add. An action without one can have any length.
            if self.budgets[root].calls.is_empty() {
                continue;
            }
            // Report in declaration order, independent of traversal order.
            let cost = self.budgets[root].cost;
            for (sum, own, statements) in [
                (&mut held.statements, cost.statements, true),
                (&mut held.bindings, cost.bindings, false),
            ] {
                if own > LIMIT {
                    *sum = sum.saturating_add(own);
                    if *sum > most {
                        return Err(self.size_error(root, statements, *sum, most));
                    }
                }
            }
        }
        Ok(())
    }

    /// What a call of the action at `i` adds to its caller, besides the call itself.
    fn added(&self, i: usize) -> Cost {
        let budget = &self.budgets[i];
        let mut cost = if budget.stored {
            Cost::default()
        } else {
            budget.cost
        };
        let params = self.actions[i].params.iter();
        let authored = params.filter(|p| !p.name.starts_with(CAPTURE)).count();
        cost.bindings = cost.bindings.saturating_add(authored);
        cost
    }

    fn cycle(&self, stack: &[(usize, usize)], target: usize, span: Span) -> SyntaxError {
        let mut pending = vec![target];
        let mut seen = BTreeSet::new();
        while let Some(i) = pending.pop() {
            if seen.insert(i) {
                if let Some(span) = self.budgets[i].write {
                    return SyntaxError {
                        id: "syntax-collection-write-cycle",
                        message: "a recursive call reaches this write; move the write to a bounded action".into(),
                        span,
                    };
                }
                pending.extend(self.budgets[i].calls.iter().map(|&(j, _)| j));
            }
        }
        let name = shown(&self.actions[target].name);
        let mut way: Vec<_> = stack
            .iter()
            .map(|&(i, _)| shown(&self.actions[i].name))
            .collect();
        way.push(name);
        SyntaxError {
            id: "syntax-call-cycle",
            message: format!(
                "calling `{name}` comes back to an action already on the way: {}; an action never calls itself, directly or through others",
                way.join(" → ")
            ),
            span,
        }
    }

    // Search the checked graph once, even if many routes reach the same action.
    // A direct site count is evidence of cost, not a claim that calls can be removed.
    fn nested_repeat(
        &self,
        root: usize,
        total: usize,
        excess: usize,
        unit: &str,
        per_call: impl Fn(usize) -> usize,
    ) -> Option<String> {
        if total == usize::MAX {
            return None;
        }
        let mut parents = vec![None; self.actions.len()];
        parents[root] = Some(root);
        let mut pending = vec![root];
        let mut best = None;
        while let Some(caller) = pending.pop() {
            let mut sites = BTreeMap::<usize, usize>::new();
            for &(target, _) in &self.budgets[caller].calls {
                if parents[target].is_none() {
                    parents[target] = Some(caller);
                    if !self.budgets[target].stored {
                        pending.push(target);
                    }
                }
                *sites.entry(target).or_default() += 1;
            }
            for (target, count) in sites {
                let score = (count - 1).saturating_mul(per_call(target));
                if score >= excess {
                    best = best.max(Some((score, caller, target, count)));
                }
            }
        }
        let (_, mut caller, target, count) = best?;
        let mut route = Vec::new();
        loop {
            route.push(format!("`{}`", shown(&self.actions[caller].name)));
            if caller == root {
                break;
            }
            caller = parents[caller]?;
        }
        route.reverse();
        let name = shown(&self.actions[target].name);
        let each = per_call(target);
        let unit = if each == 1 {
            unit.trim_end_matches('s')
        } else {
            unit
        };
        Some(format!(
            "On {}, the {count} calls to `{name}` add {each} {unit} each.",
            route.join(" → ")
        ))
    }

    /// The call at which the action at `root`, which holds `total`, passes `most`.
    fn first_over(
        &self,
        root: usize,
        total: usize,
        most: usize,
        per_call: impl Fn(usize) -> usize,
    ) -> Span {
        let calls = &self.budgets[root].calls;
        let called = calls
            .iter()
            .fold(0_usize, |sum, &(i, _)| sum.saturating_add(per_call(i)));
        let mut held = total.saturating_sub(called);
        let over = calls.iter().find(|&&(i, _)| {
            held = held.saturating_add(per_call(i));
            held > most
        });
        over.map_or(self.actions[root].span, |&(_, span)| span)
    }

    /// Refuse the action at `root`, which brings `sum` past the bound `most`.
    fn size_error(&self, root: usize, statements: bool, sum: usize, most: usize) -> SyntaxError {
        let action = &self.actions[root];
        let budget = &self.budgets[root];
        let (total, unit) = if statements {
            (budget.cost.statements, "statements")
        } else {
            (budget.cost.bindings, "argument bindings")
        };
        let caller = shown(&action.name);
        let mut message = if total == usize::MAX {
            format!("`{caller}` expands past the limit of {WORK} {unit}. ")
        } else {
            if most == LIMIT {
                format!("`{caller}` holds {total} {unit}. The limit is {LIMIT}. ")
            } else if sum == total {
                format!("`{caller}` expands to {total} {unit}. The limit is {WORK}. ")
            } else {
                format!(
                    "`{caller}` expands to {total} {unit}. With the actions before it that expand past {LIMIT}, that makes {sum}. The limit is {WORK}. "
                )
            }
        };
        if sum != total && action.name.contains('#') {
            message += "Each use of a component counts. ";
        }
        let mut sites = BTreeMap::<usize, usize>::new();
        for &(i, _) in &budget.calls {
            *sites.entry(i).or_default() += 1;
        }
        let per_call = |i: usize| {
            let cost = self.added(i);
            match (statements, self.budgets[i].stored) {
                // The call is all that its caller holds.
                (true, true) => 1,
                (true, false) => cost.statements,
                (false, _) => cost.bindings,
            }
        };
        let excess = sum - most;
        let span = self.first_over(root, total, total - excess, per_call);
        let repeated = sites
            .into_iter()
            .filter(|&(i, n)| n > 1 && per_call(i) > 0)
            .filter(|&(i, n)| !self.budgets[i].stored || n.saturating_mul(per_call(i)) >= excess)
            .max_by_key(|&(i, n)| n.saturating_mul(per_call(i)));
        if let Some((i, n)) = repeated {
            let target = &self.actions[i].name;
            let name = shown(target);
            let each = per_call(i);
            if each == usize::MAX {
                message += &format!("The {n} calls to `{name}` each exceed that limit. ");
            } else {
                message += &format!("The {n} calls to `{name}` add {each} each. ");
            }
            if self.dispatches(&action.body, target) {
                message += &format!(
                    "Select the argument with `match` and call `{name}` once when a case matches."
                );
            } else if statements && self.budgets[i].stored {
                message += &format!("Call `{name}` from fewer places.");
            } else if statements {
                message += &format!("Call `{name}` from fewer places or shorten its body.");
            } else {
                message += &format!("Call `{name}` from fewer places or pass fewer arguments.");
            }
        } else if let Some(detail) = self.nested_repeat(root, total, excess, unit, per_call) {
            message += &detail;
        } else {
            message += "Shorten the call chain or reduce the work in its actions.";
        }
        SyntaxError {
            id: "syntax-call-size",
            message,
            span,
        }
    }

    fn dispatches(&self, body: &[Stmt], target: &str) -> bool {
        let calls = |arm: &[Stmt]| matches!(arm, [s] if self.target(s) == Some((target, 1)));
        match body {
            [Stmt::MatchArms { arms, .. }] => arms.iter().all(|a| calls(&a.body)),
            [Stmt::Match { some, none, .. }] => calls(&some.1) && calls(none),
            _ => {
                // Independent guards can become one selection only if they
                // compare the same key against distinct values.
                let mut key = None;
                let mut values = BTreeSet::new();
                body.iter().all(|s| {
                    let Stmt::If {
                        cond: Expr::Binary(BinOp::Eq, lhs, rhs, _),
                        then,
                        otherwise,
                        ..
                    } = s
                    else {
                        return false;
                    };
                    let (Expr::Ident(name, _), Expr::Str(value, _)) = (&**lhs, &**rhs) else {
                        return false;
                    };
                    *key.get_or_insert(name) == name
                        && values.insert(value)
                        && calls(then)
                        && (otherwise.is_empty() || (body.len() == 1 && calls(otherwise)))
                })
            }
        }
    }

    fn expand(&mut self) -> impl Iterator<Item = (usize, Vec<Stmt>)> + use<'_, 'a> {
        self.actions.iter().enumerate().filter_map(|(i, action)| {
            if !self.budgets[i].expand {
                return None;
            }
            let mut body = action.body.clone();
            self.block(&mut body);
            #[cfg(debug_assertions)]
            if self.errors.is_empty() {
                let mut actual = Cost::default();
                actual.charge(&body, &mut |_| false);
                debug_assert_eq!(self.budgets[i].cost, actual);
            }
            Some((i, body))
        })
    }

    /// A block with every call in it expanded, at every position: a call's
    /// own body too, where step 2 finds the prop calls of a callee of the
    /// same component.
    fn block(&mut self, body: &mut [Stmt]) {
        for stmt in body {
            match stmt {
                Stmt::If {
                    then, otherwise, ..
                } => {
                    self.block(then);
                    self.block(otherwise);
                }
                Stmt::Match { some, none, .. } => {
                    self.block(&mut some.1);
                    self.block(none);
                }
                Stmt::MatchArms { arms, .. } => {
                    for arm in arms {
                        self.block(&mut arm.body);
                    }
                }
                Stmt::Command { name, args, span } if self.calls_local(name) => {
                    let authored = args.len();
                    *stmt = self.call(name, std::mem::take(args), authored, None, *span);
                }
                Stmt::Call {
                    action,
                    args,
                    authored,
                    binding,
                    span,
                    ..
                } if action.starts_with(MARK) => {
                    *stmt = self.call(
                        &action[MARK.len()..],
                        std::mem::take(args),
                        *authored,
                        *binding,
                        *span,
                    );
                }
                Stmt::Call { body, .. } if self.calls == Calls::Marked => {
                    // Local expansion numbers each component independently.
                    // Give its bindings fresh names in the lifted caller before
                    // a record merge can put two components in the same block.
                    self.rename_locals(body);
                    self.block(body);
                }
                _ => {}
            }
        }
    }

    fn rename_locals(&mut self, body: &mut [Stmt]) {
        apart(
            body,
            self.tags.1,
            self.records,
            &mut self.fresh,
            BTreeMap::new(),
        );
    }

    /// The call of `target` with `args` (`authored` of them the call's own,
    /// the rest held where the action was passed): the callee's parameters
    /// as `let`s of the arguments, then its statements, every name it binds
    /// renamed apart and its own calls expanded in turn. A call that cannot
    /// be expanded keeps no body: its refusal is made here, or by the type
    /// pass from its counts.
    fn call(
        &mut self,
        target: &str,
        args: Vec<Expr>,
        authored: usize,
        binding: Option<Span>,
        span: Span,
    ) -> Stmt {
        let callee = self.named.get(target).map(|&i| &self.actions[i]);
        let captures = callee.map_or(0, |c| {
            c.params
                .iter()
                .take_while(|p| p.name.starts_with(CAPTURE))
                .count()
        });
        let curried = (args.len() - authored).saturating_sub(captures);
        for arg in args.iter().skip(captures).take(curried) {
            if let Expr::Ident(name, _) = arg {
                self.curried_args.insert(name.clone());
            }
        }
        let body = self.body(callee, target, &args, span);
        Stmt::Call {
            action: target.to_string(),
            args,
            body,
            authored,
            curried,
            binding,
            span,
        }
    }

    fn body(
        &mut self,
        callee: Option<&Action>,
        target: &str,
        args: &[Expr],
        span: Span,
    ) -> Vec<Stmt> {
        let Some(callee) = callee else {
            if target != "?" {
                self.errors.push(SyntaxError {
                    id: "syntax-call-target",
                    message: format!("`{target}` is not an action"),
                    span,
                });
            }
            return Vec::new();
        };
        if args.len() != callee.params.len() {
            return Vec::new();
        }
        self.fresh += 1;
        if callee.params.is_empty() && name_counts(&callee.body).0 == 0 {
            let mut body = callee.body.clone();
            self.block(&mut body);
            return body;
        }
        let k = self.fresh;
        let tag = self.tags.0;
        let renamed = |p: &str| format!("{p}@{tag}{k}");
        let map: BTreeMap<String, Expr> = callee
            .params
            .iter()
            .map(|p| (p.name.clone(), Expr::Ident(renamed(&p.name), p.span)))
            .collect();
        let mut own = subst_stmts(
            &callee.body,
            &mut Subst::values(&map, self.records),
            &BTreeMap::new(),
        );
        self.rename_locals(&mut own);
        self.block(&mut own);
        let mut body: Vec<Stmt> = callee
            .params
            .iter()
            .zip(args)
            .map(|(p, arg)| Stmt::Let {
                name: renamed(&p.name),
                // A `none` or `[]` is typed by the parameter's declaration,
                // as a use's argument is by its prop's, so the callee's
                // reads of it are not reads of `?`.
                expr: match &p.ty {
                    Some(ty) if super::untyped_leaf(arg) => {
                        Expr::Typed(Box::new(arg.clone()), ty.clone(), arg.span())
                    }
                    _ => arg.clone(),
                },
                span,
            })
            .collect();
        body.extend(own);
        body
    }
}

/// A name as its author wrote it, without its component, view or data suffix. The action behind
/// a prop's `noop` shows as the prop, and the one behind a dialog button's `value` as `value`.
pub fn shown(name: &str) -> &str {
    if name.contains(crate::BOUND_DIALOG_VALUE) {
        return "value";
    }
    let name = crate::data_name(name.split('#').next().unwrap_or(name));
    let noop = name.strip_prefix(NOOP).and_then(|n| n.split(':').next());
    noop.unwrap_or(name)
}
