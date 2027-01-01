//! `lower-resource-launch-identity` (LLP 1027.005 D6): an identifying
//! argument of a resource that is this launch's own — the `epochAtZero` or
//! `seed` of an `exactTime()` resource, through a derive, a state (its
//! initial value or an action's assignment), a list or a `fn` that holds it
//! or the resource. It differs at every launch, so the answer a
//! store-reading resource kept at the last launch never matches it, and its
//! first frame never shows that answer (LLP 1027 D4); after `with` it still
//! reaches the source but does not identify the answer. So is one that
//! equals it at launch, the runner's test (`kept.rs`, `say_of_launch`): plus
//! or minus a value that is zero then (`epochAtZero + tick * 60000` with
//! `tick` starting at 0). A field of that name on
//! anything else (a saved recording's `epochAtZero`) is the app's own value,
//! and a time made from the epoch that differs from it at launch
//! (`epochAtZero + performanceNow()`) may be what a fetch is about: neither
//! is named.

use crate::repeats::Repeats;
use crate::LowerError;
use contract_syntax::{
    BinOp, Component, Expr, FnDecl, MatchPattern, Node, ResourceDecl, Span, Stmt, UnOp,
};
use std::collections::{BTreeMap, BTreeSet};

/// The fields of `exactTime()` that differ at every launch.
const OF_LAUNCH: &[&str] = &["epochAtZero", "seed"];

/// What the root's names hold, as far as the launch goes.
struct Names<'a> {
    fns: &'a [FnDecl],
    /// An `exactTime()` resource, or a name holding one.
    clocks: BTreeSet<String>,
    /// A launch's own value, or a name holding one: a derive, a state's
    /// initial value, or a state an action assigns one.
    launch: BTreeSet<String>,
    /// A state or derive that is zero at launch.
    zero: BTreeSet<String>,
}

/// A `fn` parameter and what its argument held: (name, a clock, the launch's own).
type Local = (String, bool, bool);

impl<'a> Names<'a> {
    fn of(root: &Component, fns: &'a [FnDecl]) -> Names<'a> {
        let mut names = Names {
            fns,
            clocks: root
                .resources
                .iter()
                .filter(|r| r.source == "exactTime")
                .map(|r| r.name.clone())
                .collect(),
            launch: BTreeSet::new(),
            zero: BTreeSet::new(),
        };
        // Each round adds the names the last one made known; the bindings
        // bound the rounds.
        for _ in 0..=root.states.len() + root.derives.len() {
            let (mut clocks, mut launch, mut zero) = (
                names.clocks.clone(),
                names.launch.clone(),
                names.zero.clone(),
            );
            for b in root.states.iter().chain(&root.derives) {
                if names.clock(&b.expr, &[]) {
                    clocks.insert(b.name.clone());
                }
                if names.of_launch(&b.expr, &[], 4) {
                    launch.insert(b.name.clone());
                }
                if names.zero(&b.expr, &[]) {
                    zero.insert(b.name.clone());
                }
            }
            for a in &root.actions {
                names.assigns(&a.body, &mut launch);
            }
            if clocks == names.clocks && launch == names.launch && zero == names.zero {
                break;
            }
            (names.clocks, names.launch, names.zero) = (clocks, launch, zero);
        }
        names
    }

    /// Every state a statement list assigns a launch's own value to.
    fn assigns(&self, body: &[Stmt], out: &mut BTreeSet<String>) {
        for s in body {
            match s {
                Stmt::Assign { target, expr, .. } if self.of_launch(expr, &[], 4) => {
                    out.insert(target.clone());
                }
                Stmt::If {
                    then, otherwise, ..
                } => {
                    self.assigns(then, out);
                    self.assigns(otherwise, out);
                }
                Stmt::Match { some, none, .. } => {
                    self.assigns(&some.1, out);
                    self.assigns(none, out);
                }
                Stmt::MatchArms { arms, .. } => {
                    for arm in arms {
                        self.assigns(&arm.body, out);
                    }
                }
                Stmt::Call { body, .. } => self.assigns(body, out),
                Stmt::Let { .. }
                | Stmt::Assign { .. }
                | Stmt::Command { .. }
                | Stmt::Send { .. }
                | Stmt::Refresh { .. }
                | Stmt::More { .. }
                | Stmt::Retry { .. } => {}
            }
        }
    }

    fn clock(&self, e: &Expr, locals: &[Local]) -> bool {
        match e {
            Expr::Ident(n, _) => match locals.iter().rev().find(|(l, ..)| l == n) {
                Some(&(_, clock, _)) => clock,
                None => self.clocks.contains(n),
            },
            Expr::Typed(inner, _, _) => self.clock(inner, locals),
            _ => false,
        }
    }

    /// Whether `e` is zero at launch: a literal 0, a state whose initial
    /// value is, or a derive that is; a product with one; a sum or
    /// difference of two.
    fn zero(&self, e: &Expr, locals: &[Local]) -> bool {
        match e {
            Expr::Number(n, _) => *n == 0.0,
            Expr::Ident(n, _) => !locals.iter().any(|(l, ..)| l == n) && self.zero.contains(n),
            Expr::Typed(inner, _, _) | Expr::Unary(UnOp::Neg, inner, _) => self.zero(inner, locals),
            Expr::Binary(BinOp::Mul, a, b, _) => self.zero(a, locals) || self.zero(b, locals),
            Expr::Binary(BinOp::Add | BinOp::Sub, a, b, _) => {
                self.zero(a, locals) && self.zero(b, locals)
            }
            _ => false,
        }
    }

    /// Whether `e` is the launch's own: a clock's `epochAtZero` or `seed`, a
    /// name holding one, a list holding one, a `fn` returning one (`depth`
    /// bounds the expansion), or one plus or minus a value zero at launch.
    fn of_launch(&self, e: &Expr, locals: &[Local], depth: u32) -> bool {
        match e {
            Expr::Binary(BinOp::Add, a, b, _) => {
                (self.of_launch(a, locals, depth) && self.zero(b, locals))
                    || (self.zero(a, locals) && self.of_launch(b, locals, depth))
            }
            Expr::Binary(BinOp::Sub, a, b, _) => {
                self.of_launch(a, locals, depth) && self.zero(b, locals)
            }
            Expr::Member(inner, field, _) => {
                OF_LAUNCH.contains(&field.as_str()) && self.clock(inner, locals)
            }
            Expr::Ident(n, _) => match locals.iter().rev().find(|(l, ..)| l == n) {
                Some(&(_, _, launch)) => launch,
                None => self.launch.contains(n),
            },
            Expr::Typed(inner, _, _) => self.of_launch(inner, locals, depth),
            Expr::List(items, _) => items.iter().any(|i| self.of_launch(i, locals, depth)),
            Expr::Call(name, args, _) if depth > 0 => {
                let Some(f) = self.fns.iter().find(|f| &f.name == name) else {
                    return false;
                };
                let bound: Vec<Local> = f
                    .params
                    .iter()
                    .zip(args)
                    .map(|(p, a)| {
                        (
                            p.name.clone(),
                            self.clock(a, locals),
                            self.of_launch(a, locals, depth),
                        )
                    })
                    .collect();
                self.of_launch(&f.body, &bound, depth - 1)
            }
            _ => false,
        }
    }
}

pub(super) fn launch_identity(
    root: &Component,
    file: &contract_syntax::File,
    out: &mut Vec<LowerError>,
) {
    let names = Names::of(root, &file.fns);
    // Use the expanded arguments to detect clock dependence. A repair must
    // refer to the arguments in scope where the author declared the resource.
    let declarations = std::cell::LazyCell::new(|| {
        file.components
            .iter()
            .flat_map(|c| &c.resources)
            .map(|r| (r.span, r))
            .collect::<std::collections::HashMap<_, _>>()
    });
    let mut warned = BTreeSet::new();
    // A `transient` resource keeps no answer to show (LLP 1156.005 D4).
    for r in root.resources.iter().filter(|r| !r.transient) {
        let identity = &r.args[..r.identity.unwrap_or(r.args.len())];
        for (k, arg) in identity.iter().enumerate() {
            if names.of_launch(arg, &[], 4) && warned.insert((r.span, k)) {
                let source = declarations
                    .get(&r.span)
                    .copied()
                    .filter(|d| d.args.len() == r.args.len())
                    .unwrap_or(r);
                let written = &source.args[..identity.len()];
                out.push(LowerError {
                    id: "lower-resource-launch-identity",
                    message: message(source, written, k),
                    span: written[k].span(),
                });
            }
        }
    }
}

/// LLP 1240.002 D4. A status test hides a kept answer only if the
/// settled arm renders it and the pending arm does not.
pub(super) fn keep_gated_by_pending(
    checked: &contract_types::Checked<'_>,
    repeats: &Repeats,
    out: &mut Vec<LowerError>,
) {
    let root = &checked.expanded.root;
    let kept: Bindings = root
        .resources
        .iter()
        .filter(|r| r.keep && !r.transient)
        .map(|r| (r.name.as_str(), Value::answer(&r.name)))
        .collect();
    if kept.is_empty() {
        return;
    }
    let mut scope = Scope::new(root, kept);
    let mut check = Kept {
        components: super::calls::Calls::new(checked.file, &checked.expanded),
        lists: crate::repeats::Known::new(repeats),
        calls: BTreeMap::new(),
        warned: BTreeSet::new(),
        out,
    };
    check.view(&root.view, &mut scope);
}

type Reads<'a> = BTreeSet<&'a str>;
type Bindings<'a> = Vec<(&'a str, Value<'a>)>;

#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Value<'a> {
    constant: Option<bool>,
    reads: Reads<'a>,
    // The truth value that requires this request to have settled.
    tests: BTreeSet<(bool, &'a str, Span)>,
}

impl<'a> Value<'a> {
    fn answer(name: &'a str) -> Self {
        Self {
            reads: BTreeSet::from([name]),
            ..Self::default()
        }
    }
}

struct Scope<'a> {
    values: BTreeMap<&'a str, Value<'a>>,
    derives: BTreeMap<&'a str, &'a Expr>,
    locals: Bindings<'a>,
    fill: Reads<'a>,
}

impl<'a> Scope<'a> {
    fn new(c: &'a Component, props: Bindings<'a>) -> Self {
        Self {
            values: props.into_iter().collect(),
            derives: c
                .derives
                .iter()
                .map(|d| (d.name.as_str(), &d.expr))
                .collect(),
            locals: Vec::new(),
            fill: Reads::new(),
        }
    }
}

struct Kept<'a, 'b> {
    components: super::calls::Calls<'a>,
    lists: crate::repeats::Known<'b, Bindings<'a>, Reads<'a>>,
    calls: BTreeMap<(&'a str, Bindings<'a>, Reads<'a>), Reads<'a>>,
    warned: BTreeSet<(String, u32)>,
    out: &'b mut Vec<LowerError>,
}

#[derive(Clone, Copy)]
enum Arm<'a> {
    View(&'a [Node]),
    Value(&'a Expr),
}

impl<'a> Kept<'a, '_> {
    fn view(&mut self, nodes: &'a [Node], scope: &mut Scope<'a>) -> Reads<'a> {
        let key = self.lists.key(nodes, || scope.locals.clone());
        if let Some(reads) = self.lists.get(&key) {
            return reads;
        }
        let mut reads = Reads::new();
        for node in nodes {
            match node {
                Node::When {
                    cond,
                    then,
                    otherwise,
                    ..
                } => {
                    let test = self.value(cond, scope);
                    if let Some(show) = test.constant {
                        reads.extend(self.view(if show { then } else { otherwise }, scope));
                        continue;
                    }
                    let yes = self.view(then, scope);
                    let no = self.view(otherwise, scope);
                    self.condition(test, &yes, &no);
                    reads.extend(yes);
                    reads.extend(no);
                    continue;
                }
                Node::MatchArms {
                    outcome: Some(o),
                    arms,
                    span,
                    ..
                } => {
                    reads.extend(self.outcome(
                        &o.name,
                        *span,
                        arms.iter().map(|a| (&a.pattern, Arm::View(&a.body))),
                        scope,
                    ));
                    continue;
                }
                Node::Match {
                    subject,
                    some,
                    none,
                    ..
                } => {
                    // A resource's .ok normalizes to ready ? some(answer) : none.
                    let (test, payload) = match subject {
                        Expr::Ternary(cond, yes, no, _)
                            if matches!(**no, Expr::None(_)) && matches!(**yes, Expr::Some(..)) =>
                        {
                            (self.value(cond, scope), self.value(yes, scope))
                        }
                        _ => (Value::default(), self.value(subject, scope)),
                    };
                    scope.locals.push((&some.0, payload));
                    let yes = self.view(&some.1, scope);
                    scope.locals.pop();
                    let no = self.view(none, scope);
                    self.condition(test, &yes, &no);
                    reads.extend(yes);
                    reads.extend(no);
                    continue;
                }
                Node::MatchArms { subject, arms, .. } => {
                    let payload = self.value(subject, scope);
                    for arm in arms {
                        let depth = scope.locals.len();
                        scope.locals.extend(
                            arm.pattern
                                .bindings()
                                .iter()
                                .map(|n| (n.as_str(), payload.clone())),
                        );
                        reads.extend(self.view(&arm.body, scope));
                        scope.locals.truncate(depth);
                    }
                    continue;
                }
                Node::Let {
                    name, value, body, ..
                } => {
                    let value = self.value(value, scope);
                    scope.locals.push((name, value));
                    reads.extend(self.view(body, scope));
                    scope.locals.pop();
                    continue;
                }
                Node::Use { name, args, .. } => {
                    if let Some((child, fill)) = self.components.read(node) {
                        let props: Bindings = args
                            .iter()
                            .map(|a| (a.name.as_str(), self.value(&a.value, scope)))
                            .collect();
                        let call = (name.as_str(), props, self.view(fill, scope));
                        if !self.calls.contains_key(&call) {
                            let mut inner = Scope::new(child, call.1.clone());
                            inner.fill = call.2.clone();
                            let rendered = self.view(&child.view, &mut inner);
                            self.calls.insert(call.clone(), rendered);
                        }
                        reads.extend(&self.calls[&call]);
                        continue;
                    }
                }
                Node::Children { .. } => reads.extend(&scope.fill),
                Node::Each { list, .. } => reads.extend(self.value(list, scope).reads),
                Node::Element {
                    positional, attrs, ..
                } => {
                    let attrs = attrs
                        .iter()
                        .filter(|a| !contract_types::is_handler(&a.name, &a.value));
                    for e in positional.iter().chain(attrs.map(|a| &a.value)) {
                        reads.extend(self.value(e, scope).reads);
                    }
                }
                _ => {
                    for e in node.exprs() {
                        reads.extend(self.value(e, scope).reads);
                    }
                }
            }
            for (body, binds) in node.scoped_child_lists() {
                if body.is_empty() {
                    continue;
                }
                let depth = scope.locals.len();
                scope
                    .locals
                    .extend(binds.iter().map(|n| (n, Value::default())));
                reads.extend(self.view(body, scope));
                scope.locals.truncate(depth);
            }
        }
        if key.is_some() {
            self.lists.set(key, reads.clone());
        }
        reads
    }

    fn value(&mut self, e: &'a Expr, scope: &mut Scope<'a>) -> Value<'a> {
        let mut value = Value::default();
        match e {
            Expr::Ident(n, _) => {
                if let Some((_, local)) = scope.locals.iter().rev().find(|(name, _)| *name == n) {
                    return local.clone();
                }
                // Resolve a derive once, outside the caller's local bindings.
                if let Some(expr) = scope.derives.remove(n.as_str()) {
                    let locals = std::mem::take(&mut scope.locals);
                    let derived = self.value(expr, scope);
                    scope.locals = locals;
                    scope.values.insert(n, derived);
                }
                return scope.values.get(n.as_str()).cloned().unwrap_or_default();
            }
            Expr::Let {
                name, value, body, ..
            } => {
                let bound = self.value(value, scope);
                scope.locals.push((name, bound));
                let result = self.value(body, scope);
                scope.locals.pop();
                return result;
            }
            Expr::Bool(b, _) => value.constant = Some(*b),
            Expr::Typed(inner, ..) => return self.value(inner, scope),
            Expr::Unary(UnOp::Not, inner, _) => {
                value = self.value(inner, scope);
                value.constant = value.constant.map(|b| !b);
                value.tests = value
                    .tests
                    .into_iter()
                    .map(|(truth, n, s)| (!truth, n, s))
                    .collect();
            }
            Expr::Binary(op @ (BinOp::And | BinOp::Or), a, b, _) => {
                for child in [a, b] {
                    let part = self.value(child, scope);
                    value.reads.extend(part.reads);
                    value.tests.extend(
                        part.tests
                            .into_iter()
                            .filter(|(truth, ..)| *truth == matches!(op, BinOp::And)),
                    );
                }
            }
            Expr::Call(f, args, span) if f == "pending" => {
                if let Some(Expr::Ident(n, _)) = args.first() {
                    if scope.values.contains_key(n.as_str()) {
                        value.tests.insert((false, n, *span));
                    }
                }
            }
            Expr::Call(f, ..) if matches!(f.as_str(), "current" | "failed" | "failure") => {}
            Expr::Ternary(cond, yes, no, _) => {
                let test = self.value(cond, scope);
                if let Some(show) = test.constant {
                    return self.value(if show { yes } else { no }, scope);
                }
                let yes = self.value(yes, scope);
                let no = self.value(no, scope);
                // A result requires settlement only if every arm that can
                // produce it requires settlement of the same resource.
                for (arm, other) in [(&yes, &no), (&no, &yes)] {
                    for &(truth, name, span) in &arm.tests {
                        if other.constant == Some(!truth)
                            || other.tests.iter().any(|&(t, n, _)| t == truth && n == name)
                        {
                            value.tests.insert((truth, name, span));
                        }
                    }
                }
                for &(branch, name, span) in &test.tests {
                    let other = if branch { &no } else { &yes };
                    if let Some(b) = other.constant {
                        value.tests.insert((!b, name, span));
                    }
                }
                self.condition(test, &yes.reads, &no.reads);
                value.reads.extend(yes.reads);
                value.reads.extend(no.reads);
            }
            Expr::EnumMatch {
                outcome: Some(o),
                arms,
                span,
                ..
            } => {
                value.reads = self.outcome(
                    &o.name,
                    *span,
                    arms.iter().map(|a| (&a.pattern, Arm::Value(&a.body))),
                    scope,
                );
            }
            _ => {
                for (child, binds) in e.scoped_operands() {
                    let depth = scope.locals.len();
                    scope
                        .locals
                        .extend(binds.iter().map(|n| (n, Value::default())));
                    value.reads.extend(self.value(child, scope).reads);
                    scope.locals.truncate(depth);
                }
            }
        }
        value
    }

    fn condition(&mut self, test: Value<'a>, yes: &Reads<'a>, no: &Reads<'a>) {
        for (truth, name, span) in test.tests {
            let (shown, other) = if truth { (yes, no) } else { (no, yes) };
            if shown.contains(name) && !other.contains(name) {
                self.warn(name, span);
            }
        }
    }

    fn outcome(
        &mut self,
        name: &'a str,
        span: Span,
        arms: impl Iterator<Item = (&'a MatchPattern, Arm<'a>)>,
        scope: &mut Scope<'a>,
    ) -> Reads<'a> {
        let mut reads = Reads::new();
        let (mut ok, mut pending, mut fallback) = (None, None, false);
        for (pattern, body) in arms {
            let depth = scope.locals.len();
            let answer = pattern.variant_name() == Some("Ok");
            let payload = if answer {
                scope.values.get(name).cloned().unwrap_or_default()
            } else {
                Value::default()
            };
            scope.locals.extend(
                pattern
                    .bindings()
                    .iter()
                    .map(|n| (n.as_str(), payload.clone())),
            );
            let arm = match body {
                Arm::View(nodes) => self.view(nodes, scope),
                Arm::Value(e) => self.value(e, scope).reads,
            };
            scope.locals.truncate(depth);
            let shown = arm.contains(name);
            match pattern.variant_name() {
                Some("Ok") => ok = Some(shown),
                Some("Pending") => pending = Some(shown),
                None => fallback = shown,
                _ => {}
            }
            reads.extend(arm);
        }
        if ok.unwrap_or(fallback) && !pending.unwrap_or(fallback) {
            self.warn(name, span);
        }
        reads
    }

    fn warn(&mut self, res: &str, span: Span) {
        let name = authored(res);
        if self.warned.insert((name.to_owned(), span.line)) {
            self.out.push(LowerError {
                id: "lower-keep-gated-by-pending",
                message: format!(
                    "`{name}` says `keep`, so commit 0 holds its last kept answer while the relaunch refresh is still pending; gating rendering on `!pending({name})` or `{name} is Ok` hides the kept first frame until the network replies. Render from `{name}`'s value directly (or check `current({name})` only for a refreshing indicator)"
                ),
                span,
            });
        }
    }
}

/// The warning for `r`'s identifying argument `k`, with the declaration it
/// would be. The source receives the call's arguments and then the ones
/// after `with`, in order: an argument moved from the end of the call keeps
/// its place, one moved from before another changes the source's
/// parameters too.
fn message(r: &ResourceDecl, identity: &[Expr], k: usize) -> String {
    let name = authored(&r.name);
    let said = written(&identity[k]);
    let rest: Vec<String> = identity
        .iter()
        .enumerate()
        .filter(|&(j, _)| j != k)
        .map(|(_, e)| written(e))
        .collect();
    let context: Vec<String> = std::iter::once(said.clone())
        .chain(r.args[identity.len()..].iter().map(written))
        .collect();
    let declaration = format!(
        "resource {name} = {}({}) with {}",
        r.source,
        rest.join(", "),
        context.join(", ")
    );
    let order = if k + 1 == identity.len() {
        "the source receives it where it did".to_string()
    } else {
        format!(
            "the source then receives it after the call's other arguments, so change `{}`'s parameters to that order too",
            r.source
        )
    };
    format!(
        "`{name}`'s kept answer is never shown at launch because `{said}` changes every launch: a store-reading resource's first frame shows the answer kept at the last launch only when its identifying arguments match. Pass it after `with` (`{declaration}`), which still reaches the source but is not counted; {order}",
    )
}

/// A lifted or hoisted identifier without its inliner suffix (`#hash`, `@Component`).
pub(super) fn authored(name: &str) -> &str {
    let name = contract_syntax::inline::calls::shown(name);
    name.split('@').next().unwrap_or(name)
}

/// An argument as written, for the declaration the warning suggests:
/// names, members, literals and calls of them; anything else `…`.
fn written(e: &Expr) -> String {
    match e {
        Expr::Member(inner, field, _) => format!("{}.{field}", written(inner)),
        Expr::Ident(n, _) => authored(n).into(),
        Expr::Number(n, _) => n.to_string(),
        Expr::Str(s, _) => format!("{s:?}"),
        Expr::Bool(b, _) => b.to_string(),
        Expr::Call(name, args, _) => format!(
            "{}({})",
            authored(name),
            args.iter().map(written).collect::<Vec<_>>().join(", ")
        ),
        Expr::Typed(inner, _, _) => written(inner),
        _ => "…".into(),
    }
}
