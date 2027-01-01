//! `lower-count-plural` (LLP 1116.004 D4): a number written straight
//! before a plural noun, `${n} cards`, reads "1 cards" when the count is
//! one. The compiler names the missing plural rule where the count is
//! written, so the author can supply the singular and plural forms.
//!
//! The number is the type checker's: a string (`${name} votes`) is never
//! named, nor anything it cannot type. A template under a choice made on
//! the count (`n == 1 ? … : …`, `if n == 1` in a view or an action) is the
//! author's choice already, and under `if n > 12` the count `n` is never one.
//! A unit's abbreviation (`lbs`, `mins`) is the same for one, and `%` is no
//! word. Counts after `of` (`${done} of ${total} cards`) are checked too,
//! since the total can be 1.

use crate::repeats::{Once, Repeats};
use crate::LowerError;
use contract_syntax::same::same;
use contract_syntax::{BinOp, Expr, Node, Span, Stmt, TemplatePart, UnOp};
use contract_types::{infer, Checked, Ref, Scope, Shapes, Ty};
use std::collections::BTreeSet;

/// Plurals the suffix rules in [`plural_after`] would miss or misread.
const IRREGULAR: &[(&str, &str)] = &[
    ("people", "person"),
    ("children", "child"),
    ("men", "man"),
    ("women", "woman"),
    ("feet", "foot"),
    ("teeth", "tooth"),
    ("mice", "mouse"),
    ("geese", "goose"),
    ("movies", "movie"),
    ("cookies", "cookie"),
    ("calories", "calorie"),
    ("lives", "life"),
    ("sizes", "size"),
    ("prizes", "prize"),
    ("quizzes", "quiz"),
    ("bonuses", "bonus"),
];

/// Words ending in `s` that are not a plural noun after a number, and the
/// abbreviations a unit keeps for one (`1 lbs` is how it is written).
const NOT_PLURAL: &[&str] = &[
    "was",
    "has",
    "does",
    "yes",
    "its",
    "always",
    "perhaps",
    "whereas",
    "thus",
    "lbs",
    "hrs",
    "mins",
    "secs",
    "yrs",
    "pts",
    "fps",
    "kbps",
    "mbps",
    "gbps",
    "ozs",
    "kgs",
    "pcs",
    "species",
    "series",
    "means",
    "news",
    "headquarters",
    "crossroads",
    "aircraft",
];

/// Words that make the number after them a name: `Ch. ${n} begins`. Capitals
/// keep the count in `this week ${n} events`.
const LABELS: &[&str] = &[
    "#", "No.", "Ch.", "Chapter", "Page", "Day", "Week", "Step", "Round", "Part", "Level",
];

/// The plural noun a template's text opens with after a space, and its
/// singular: `" cards left"` is `cards`, `card`.
fn plural_after(text: &str) -> Option<(String, String)> {
    let word: String = text
        .strip_prefix(' ')?
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    let lower = word.to_ascii_lowercase();
    if let Some(&(_, one)) = IRREGULAR.iter().find(|(many, _)| *many == lower) {
        let mut one = one.to_owned();
        if word.bytes().all(|b| b.is_ascii_uppercase()) {
            one.make_ascii_uppercase();
        } else if word.as_bytes()[0].is_ascii_uppercase() {
            one[..1].make_ascii_uppercase();
        }
        return Some((word, one));
    }
    let plural = lower.len() >= 3
        && lower.ends_with('s')
        && !["ss", "us", "is"].iter().any(|end| lower.ends_with(end))
        && !NOT_PLURAL.contains(&lower.as_str())
        && !acronym(&word, text);
    if !plural {
        return None;
    }
    let one = if let Some(stem) = word.strip_suffix("ies") {
        format!("{stem}y")
    } else if ["ches", "shes", "sses", "xes", "zes"]
        .iter()
        .any(|end| lower.ends_with(end))
    {
        word[..word.len() - 2].to_string()
    } else {
        word[..word.len() - 1].to_string()
    };
    Some((word, one))
}

/// Whether a template in `e` can be named, so that the types of the names it reads matter. Values
/// that components pass on nest a `let` a component. To infer each of those again would visit the
/// innermost once for every component.
fn counts_a_noun(e: &Expr) -> bool {
    let counts = |pair: &[TemplatePart]| matches!(pair, [TemplatePart::Expr(_), TemplatePart::Text(text)] if plural_after(text).is_some());
    e.walk()
        .any(|e| matches!(e, Expr::Template(parts, _) if parts.windows(2).any(counts)))
}

/// Whether `word` is an acronym, as in `3 GPS points`: capitals beside words that are not, or
/// that no vowel makes a word. In `3 CARDS LEFT` the whole text is in capitals.
fn acronym(word: &str, text: &str) -> bool {
    word.bytes().all(|b| b.is_ascii_uppercase())
        && (text.bytes().any(|b| b.is_ascii_lowercase())
            || !word.contains(['A', 'E', 'I', 'O', 'U', 'Y']))
}

/// `index + 1` after a capitalised word, `Frame ${index + 1} digits`, is a position.
fn next(e: &Expr) -> bool {
    matches!(e, Expr::Binary(BinOp::Add, _, one, _) if matches!(**one, Expr::Number(1.0, _)))
}

/// Whether a condition chooses on a count being one: a comparison with 1
/// (`n == 1`, `n > 1`), or `n < 2`, `n >= 2`, through `and`, `or`, `not`.
fn on_one(cond: &Expr) -> bool {
    let is = |e: &Expr, v: f64| matches!(e, Expr::Number(n, _) if *n == v);
    match cond {
        Expr::Binary(BinOp::And | BinOp::Or, a, b, _) => on_one(a) || on_one(b),
        Expr::Binary(
            op @ (BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge),
            a,
            b,
            _,
        ) => {
            is(a, 1.0)
                || is(b, 1.0)
                || (matches!(op, BinOp::Lt | BinOp::Ge) && is(b, 2.0))
                || (matches!(op, BinOp::Gt | BinOp::Le) && is(a, 2.0))
        }
        Expr::Unary(UnOp::Not, inner, _) | Expr::Typed(inner, _, _) => on_one(inner),
        Expr::Let { body, .. } => on_one(body),
        _ => false,
    }
}

/// The counts that are never one where `cond` is `holds`: `n` for `n > 12` and `12 <= n`, and
/// `-n` and `0 - n` for `n < -1` and `n != -1`.
fn never_one(cond: &Expr, holds: bool) -> Vec<Expr> {
    let (low, high, limit) = match (cond, holds) {
        (Expr::Binary(BinOp::And, a, b, _), true) => {
            return [never_one(a, true), never_one(b, true)].concat()
        }
        (Expr::Binary(BinOp::Eq, a, b, _), false) | (Expr::Binary(BinOp::Ne, a, b, _), true) => {
            let minus = b.numeric_literal() == Some(-1.0);
            return if minus { negated(a) } else { Vec::new() };
        }
        (Expr::Binary(BinOp::Gt, a, b, _), true) => (b, a, 1.0),
        (Expr::Binary(BinOp::Lt, a, b, _), true) => (a, b, 1.0),
        (Expr::Binary(BinOp::Ge, a, b, _), true) => (b, a, 2.0),
        (Expr::Binary(BinOp::Le, a, b, _), true) => (a, b, 2.0),
        _ => return Vec::new(),
    };
    if low.numeric_literal().is_some_and(|n| n >= limit) {
        vec![(**high).clone()]
    } else if high.numeric_literal().is_some_and(|n| n <= -limit) {
        negated(low)
    } else {
        Vec::new()
    }
}

/// `-n` and `0 - n`, as [`same`] compares them.
fn negated(n: &Expr) -> Vec<Expr> {
    let (at, n) = (n.span(), Box::new(n.clone()));
    let zero = Box::new(Expr::Number(0.0, at));
    vec![
        Expr::Unary(UnOp::Neg, n.clone(), at),
        Expr::Binary(BinOp::Sub, zero, n, at),
    ]
}

struct Counts<'a> {
    shapes: &'a Shapes,
    /// A component used twice is inlined twice: one line for its source.
    seen: BTreeSet<(u32, u32, u32, u32)>,
    /// The counts that some condition keeps from being one, each once.
    limited: Vec<Expr>,
    /// Those of the conditions around this place, by their index in `limited`.
    past: BTreeSet<usize>,
    once: Once<'a, (bool, BTreeSet<usize>)>,
    out: Vec<LowerError>,
}

impl Counts<'_> {
    /// Visit the branch in which `cond` is `holds`.
    fn under(&mut self, cond: &Expr, holds: bool, visit: impl FnOnce(&mut Self)) {
        let mut added = Vec::new();
        for count in never_one(cond, holds) {
            let known = self
                .limited
                .iter()
                .position(|limited| same(limited, &count));
            let at = known.unwrap_or_else(|| {
                self.limited.push(count);
                self.limited.len() - 1
            });
            added.extend(self.past.insert(at).then_some(at));
        }
        visit(self);
        self.past.retain(|at| !added.contains(at));
    }

    fn number(&self, e: &Expr, scope: &Scope) -> bool {
        matches!(infer(e, scope, self.shapes), Ok(Ty::Number))
    }

    /// The type of `value`, which `body` reads by a name, or unknown where no count needs it.
    fn bound(&self, value: &Expr, body: &Expr, scope: &Scope) -> Ty {
        if !counts_a_noun(body) {
            return Ty::Unknown;
        }
        #[cfg(test)]
        tests::INFERRED.set(tests::INFERRED.get() + 1);
        infer(value, scope, self.shapes).unwrap_or(Ty::Unknown)
    }

    fn template(&mut self, parts: &[TemplatePart], span: Span, scope: &Scope) {
        for (i, pair) in parts.windows(2).enumerate() {
            let [TemplatePart::Expr(x), TemplatePart::Text(text)] = pair else {
                continue;
            };
            if let Some(TemplatePart::Text(before)) = i.checked_sub(1).map(|i| &parts[i]) {
                // In `${wide} × ${tall} patches` the noun counts the product.
                if i > 1 && ["×", "x", "by"].contains(&before.trim()) {
                    continue;
                }
                let word = before.split_whitespace().last().unwrap_or_default();
                if LABELS.contains(&word) || next(x) && word.starts_with(char::is_uppercase) {
                    continue;
                }
            }
            let Some((many, one)) = plural_after(text) else {
                continue;
            };
            if self.past.iter().any(|&at| same(&self.limited[at], x))
                || !self.number(x, scope)
                || !self
                    .seen
                    .insert((span.source_id, span.line, span.col, span.end_col))
            {
                continue;
            }
            self.out.push(LowerError {
                id: "lower-count-plural",
                message: format!(
                    "this count reads \"1 {many}\" when it is 1: choose the noun by the number, `${{n}} ${{n == 1 ? \"{one}\" : \"{many}\"}}` with the count as `n`, or a `fn` that words every count (`contract vocab plural`)"
                ),
                // An argument put in its place keeps the span of where it was passed.
                span: Some(x.span())
                    .filter(|at| (at.source_id, at.line) == (span.source_id, span.line))
                    .unwrap_or(span),
            });
        }
    }

    /// Every template in `e`, with what its choices and bindings say.
    fn expr(&mut self, e: &Expr, scope: &Scope, chosen: bool) {
        match e {
            Expr::Template(parts, span) => {
                if !chosen {
                    self.template(parts, *span, scope);
                }
                for p in parts {
                    if let TemplatePart::Expr(x) = p {
                        self.expr(x, scope, chosen);
                    }
                }
            }
            Expr::Ternary(cond, yes, no, _) => {
                self.expr(cond, scope, chosen);
                let chosen = chosen || on_one(cond);
                self.under(cond, true, |counts| counts.expr(yes, scope, chosen));
                self.under(cond, false, |counts| counts.expr(no, scope, chosen));
            }
            Expr::Match {
                subject,
                var,
                some,
                none,
                ..
            } => {
                self.expr(subject, scope, chosen);
                let bound = match self.bound(subject, some, scope) {
                    Ty::Option(t) => *t,
                    _ => Ty::Unknown,
                };
                let mut inner = scope.clone();
                inner.push_region(Some((var.clone(), Ref::Bound(0), bound)));
                self.expr(some, &inner, chosen);
                self.expr(none, scope, chosen);
            }
            Expr::Let {
                name, value, body, ..
            } => {
                self.expr(value, scope, chosen);
                let mut inner = scope.clone();
                let ty = self.bound(value, body, scope);
                inner.push(vec![(name.clone(), Ref::Bound(0), ty)]);
                self.expr(body, &inner, chosen);
            }
            Expr::Arrow { params, body, .. } => {
                let mut inner = scope.clone();
                inner.push(
                    params
                        .iter()
                        .map(|p| (p.clone(), Ref::Bound(0), Ty::Unknown))
                        .collect(),
                );
                self.expr(body, &inner, chosen);
            }
            _ => {
                for x in e.operands() {
                    self.expr(x, scope, chosen);
                }
            }
        }
    }

    /// Expansion gives each name one meaning, so the scope of a list is the same at each place.
    fn nodes(&mut self, nodes: &[Node], scope: &Scope, chosen: bool) {
        if !self.once.first(nodes, || (chosen, self.past.clone())) {
            return;
        }
        for node in nodes {
            match node {
                Node::Element {
                    positional,
                    attrs,
                    children,
                    ..
                } => {
                    for e in positional.iter().chain(attrs.iter().map(|a| &a.value)) {
                        self.expr(e, scope, chosen);
                    }
                    self.nodes(children, scope, chosen);
                }
                Node::When {
                    cond,
                    then,
                    otherwise,
                    ..
                } => {
                    self.expr(cond, scope, chosen);
                    let chosen = chosen || on_one(cond);
                    self.under(cond, true, |counts| counts.nodes(then, scope, chosen));
                    self.under(cond, false, |counts| counts.nodes(otherwise, scope, chosen));
                }
                Node::Each {
                    var,
                    index,
                    list,
                    body,
                    ..
                } => {
                    self.expr(list, scope, chosen);
                    let item = match infer(list, scope, self.shapes) {
                        Ok(Ty::List(t) | Ty::BoundedList(t, _)) => *t,
                        _ => Ty::Unknown,
                    };
                    let mut inner = scope.clone();
                    inner.push_each(var, index.as_deref(), item);
                    self.nodes(body, &inner, chosen);
                }
                Node::Match {
                    subject,
                    some,
                    none,
                    ..
                } => {
                    self.expr(subject, scope, chosen);
                    let bound = match infer(subject, scope, self.shapes) {
                        Ok(Ty::Option(t)) => *t,
                        _ => Ty::Unknown,
                    };
                    let mut inner = scope.clone();
                    inner.push_region(Some((some.0.clone(), Ref::Bound(0), bound)));
                    self.nodes(&some.1, &inner, chosen);
                    let mut none_scope = scope.clone();
                    none_scope.push_region(None);
                    self.nodes(none, &none_scope, chosen);
                }
                Node::MatchArms {
                    subject,
                    outcome,
                    arms,
                    ..
                } => {
                    self.expr(subject, scope, chosen);
                    if let Some(o) = outcome {
                        if let Some(g) = &o.gate {
                            self.expr(g, scope, chosen);
                        }
                    }
                    for arm in arms {
                        let mut inner = scope.clone();
                        inner.push_region(None);
                        let binds: Vec<_> = arm
                            .pattern
                            .bindings()
                            .iter()
                            .filter(|b| b.as_str() != "_")
                            .enumerate()
                            .map(|(i, b)| (b.clone(), Ref::Local(i as u32), Ty::Unknown))
                            .collect();
                        if !binds.is_empty() {
                            inner.push(binds);
                        }
                        self.nodes(&arm.body, &inner, true);
                    }
                }
                Node::Let {
                    name, value, body, ..
                } => {
                    self.expr(value, scope, chosen);
                    let ty = infer(value, scope, self.shapes).unwrap_or(Ty::Unknown);
                    let mut inner = scope.clone();
                    inner.push(vec![(name.clone(), Ref::Local(0), ty)]);
                    self.nodes(body, &inner, chosen);
                }
                Node::WithStyle { attrs, body, .. } => {
                    for a in attrs {
                        self.expr(&a.value, scope, chosen);
                    }
                    self.nodes(body, scope, chosen);
                }
                Node::Section {
                    attrs, when, body, ..
                } => {
                    for a in attrs {
                        self.expr(&a.value, scope, chosen);
                    }
                    if let Some(w) = when {
                        self.expr(w, scope, chosen);
                    }
                    self.nodes(body, scope, chosen);
                }
                Node::Use { args, children, .. } => {
                    for a in args {
                        self.expr(&a.value, scope, chosen);
                    }
                    self.nodes(children, scope, chosen);
                }
                Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
            }
        }
    }

    fn stmts(&mut self, body: &[Stmt], scope: &Scope, chosen: bool) {
        let mut scope = scope.clone();
        for s in body {
            match s {
                Stmt::Let { name, expr, .. } => {
                    self.expr(expr, &scope, chosen);
                    let ty = infer(expr, &scope, self.shapes).unwrap_or(Ty::Unknown);
                    scope.push(vec![(name.clone(), Ref::Bound(0), ty)]);
                }
                Stmt::Assign { expr, .. } => self.expr(expr, &scope, chosen),
                Stmt::Command { args, .. } | Stmt::Send { args, .. } => {
                    for a in args.iter().chain(s.send_key()) {
                        self.expr(a, &scope, chosen);
                    }
                }
                Stmt::If {
                    cond,
                    then,
                    otherwise,
                    ..
                } => {
                    self.expr(cond, &scope, chosen);
                    let chosen = chosen || on_one(cond);
                    self.under(cond, true, |counts| counts.stmts(then, &scope, chosen));
                    self.under(cond, false, |counts| {
                        counts.stmts(otherwise, &scope, chosen)
                    });
                }
                Stmt::Match {
                    subject,
                    some,
                    none,
                    ..
                } => {
                    self.expr(subject, &scope, chosen);
                    let bound = match infer(subject, &scope, self.shapes) {
                        Ok(Ty::Option(t)) => *t,
                        _ => Ty::Unknown,
                    };
                    let mut inner = scope.clone();
                    inner.push_region(Some((some.0.clone(), Ref::Bound(0), bound)));
                    self.stmts(&some.1, &inner, chosen);
                    self.stmts(none, &scope, chosen);
                }
                Stmt::MatchArms {
                    subject,
                    outcome,
                    arms,
                    ..
                } => {
                    self.expr(subject, &scope, chosen);
                    if let Some(o) = outcome {
                        if let Some(g) = &o.gate {
                            self.expr(g, &scope, chosen);
                        }
                    }
                    for arm in arms {
                        let mut inner = scope.clone();
                        let binds: Vec<_> = arm
                            .pattern
                            .bindings()
                            .iter()
                            .filter(|b| b.as_str() != "_")
                            .enumerate()
                            .map(|(i, b)| (b.clone(), Ref::Local(i as u32), Ty::Unknown))
                            .collect();
                        if !binds.is_empty() {
                            inner.push(binds);
                        }
                        self.stmts(&arm.body, &inner, true);
                    }
                }
                Stmt::Call { args, body, .. } => {
                    for a in args {
                        self.expr(a, &scope, chosen);
                    }
                    self.stmts(body, &scope, chosen);
                }
                Stmt::Refresh { .. } | Stmt::More { .. } | Stmt::Retry { .. } => {}
            }
        }
    }
}

/// `lower-count-plural`'s sites in the expanded root: its view, derives,
/// states and actions, and the file's `fn`s.
pub(super) fn count_plural(checked: &Checked<'_>, repeats: &Repeats) -> Vec<LowerError> {
    let root = &checked.expanded.root;
    let Some(types) = checked.types.components.first() else {
        return Vec::new();
    };
    let shapes = &checked.types.shapes;
    let mut counts = Counts {
        shapes,
        seen: BTreeSet::new(),
        limited: Vec::new(),
        past: BTreeSet::new(),
        once: Once::new(repeats),
        out: Vec::new(),
    };
    let scope = checked.types.component_scope(root, types);
    for f in &checked.file.fns {
        let params = shapes
            .fns
            .get(&f.name)
            .map(|(p, _)| p.as_slice())
            .unwrap_or_default();
        let mut inner = Scope::default();
        inner.push(
            f.params
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let ty = params.get(i).cloned().unwrap_or(Ty::Unknown);
                    (p.name.clone(), Ref::Param(i as u32), ty)
                })
                .collect(),
        );
        counts.expr(&f.body, &inner, false);
    }
    for b in root.states.iter().chain(&root.derives) {
        counts.expr(&b.expr, &scope, false);
    }
    for (i, a) in root.actions.iter().enumerate() {
        let params = types.actions.get(i).map(Vec::as_slice).unwrap_or_default();
        let mut inner = scope.clone();
        inner.enter_action();
        inner.push(
            a.params
                .iter()
                .enumerate()
                .map(|(j, p)| {
                    let ty = params.get(j).cloned().unwrap_or(Ty::Unknown);
                    (p.name.clone(), Ref::Param(j as u32), ty)
                })
                .collect(),
        );
        counts.stmts(&a.body, &inner, false);
    }
    counts.nodes(&root.view, &scope, false);
    let mut out = counts.out;
    out.sort_by_key(|e| (e.span.source_id, e.span.line, e.span.col));
    out
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    thread_local! {
        pub(super) static INFERRED: Cell<usize> = const { Cell::new(0) };
    }

    /// `label` at the end of a chain of components, each of which passes on a computed record:
    /// how often it is named, and how many types of bound values that took.
    fn chain(depth: usize, label: &str) -> (usize, usize) {
        let mut source = String::from(
            "type R = { a: number, b: number }\ncomponent App:\n  state n = 1\n  view:\n    Stage0(r0=R(a=n, b=n))\n",
        );
        for stage in 0..depth {
            source += &match stage {
                0 => "component Stage0(r0: R):\n".to_owned(),
                _ => format!("component Stage{stage}:\n  inject:\n    r{stage}: R\n"),
            };
            let next = stage + 1;
            source += &if next == depth {
                format!(
                    "  derive r = r{stage}\n  derive total = r.a + r.b\n  derive label = {label}\n  view:\n    text label\n"
                )
            } else {
                format!("  provide:\n    r{next} = R(a=r{stage}.a + 1, b=r{stage}.b)\n  view:\n    Stage{next}()\n")
            };
        }
        let file = contract_syntax::parse(&source).unwrap();
        let checked = contract_types::check(&file, crate::tags::style).unwrap();
        INFERRED.set(0);
        let named = super::count_plural(&checked, &Default::default()).len();
        (named, INFERRED.get())
    }

    #[test]
    fn only_a_counted_noun_needs_the_types_of_the_values_around_it() {
        for depth in [4, 12, 20] {
            assert_eq!(chain(depth, "`${r.a} of ${total}`"), (0, 0));
            // The record and `total` are bound around the template in the last component.
            assert_eq!(chain(depth, "`${total + total} cards`"), (1, 2));
        }
    }
}
