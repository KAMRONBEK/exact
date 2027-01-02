//! Capture-avoiding substitution of names by expressions (or by other
//! names), the one operation inlining is built from.
//!
//! A [`Subst`] holds its replacements by reference and the binders in force
//! where it is being applied. A binder hides a replacement of its own name;
//! when some replacement mentions the binder's name, the binder is renamed
//! apart — to `x@1`, a spelling no author can write — so an expression a
//! parent passes in can never be captured by a child's `match` or `let`.

use crate::ast::{
    Action, EnumMatchArm, Expr, MatchPattern, OutcomeSubject, ResourceDecl, ResourceEach, Stmt,
    StmtMatchArm, TemplatePart, VISIT,
};
use crate::class::eval_const_bool;
use crate::normalize_vnext::sizing;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

pub(super) enum Replacement<'a> {
    Name(&'a str),
    Expr(&'a Expr),
}

pub(super) trait SubstitutionValue: Clone {
    fn replacement(&self) -> Replacement<'_>;
    /// Add the names that occur free in the replacement.
    fn free_names(&self, out: &mut BTreeSet<String>);
}

impl SubstitutionValue for String {
    fn replacement(&self) -> Replacement<'_> {
        Replacement::Name(self)
    }
    fn free_names(&self, out: &mut BTreeSet<String>) {
        out.insert(self.clone());
    }
}

impl SubstitutionValue for Expr {
    fn replacement(&self) -> Replacement<'_> {
        match self {
            Expr::Ident(name, _) => Replacement::Name(name),
            expr => Replacement::Expr(expr),
        }
    }
    fn free_names(&self, out: &mut BTreeSet<String>) {
        free_names(self, &mut Vec::new(), out)
    }
}

/// Resource names and request identities in one component use.
#[derive(Clone, Default)]
pub(super) struct Resources {
    pub names: BTreeMap<String, String>,
    pub inputs: Option<Box<super::status::Inputs>>,
    /// The visit ID or row key that owns each request.
    pub visits: BTreeMap<String, Expr>,
}

/// Replacements by name, applied under the binders in force.
pub(super) struct Subst<'m, T> {
    map: &'m BTreeMap<String, T>,
    /// Every name free in some replacement, computed at the first binder.
    free: OnceCell<BTreeSet<String>>,
    /// Binders in force, innermost last: each hides its name's replacement,
    /// and a renamed one replaces its name by the new spelling.
    binders: Vec<(String, Option<String>)>,
    /// Whether a call's name is replaced too. Renamed locals (a view's loop
    /// and `match` variables) are values, never callable, so a call that
    /// spells one names a function (`t("key")` beside `for t in …`).
    calls: bool,
    /// Value props, injects, states, device facts and derives replace value
    /// reads only, even when a derive's body looks like a curried action.
    pub(super) value_only: &'m BTreeSet<String>,
    /// Declared constructors keep their head when called with named fields.
    records: &'m BTreeSet<String>,
    /// Calls written in a store, which no action of the component that owns it takes.
    kept: &'m BTreeSet<crate::Span>,
    /// What a called action's body is substituted with past its parameters'
    /// `let`s (LLP 1089 D2): nothing, when this substitution is of the
    /// caller's own names, which the callee never reads; the component's
    /// names, when lifting substitutes them into caller and callee alike.
    callee: Option<&'m BTreeMap<String, T>>,
    /// Route-component resources lifted into visit-keyed root `each` resources:
    /// `pending(r)`, `failed(r)`, `failure(r)` and `refresh r` name the lifted
    /// resource identifier even though value reads of `r` expand to the
    /// visit-lookup expression.
    pub(super) resources: Option<&'m Resources>,
}

impl<'m, T: SubstitutionValue> Subst<'m, T> {
    pub(super) fn new(map: &'m BTreeMap<String, T>, records: &'m BTreeSet<String>) -> Self {
        static EMPTY: BTreeSet<String> = BTreeSet::new();
        static NO_CALLS: BTreeSet<crate::Span> = BTreeSet::new();
        Subst {
            map,
            free: OnceCell::new(),
            binders: Vec::new(),
            calls: true,
            value_only: &EMPTY,
            records,
            kept: &NO_CALLS,
            callee: None,
            resources: None,
        }
    }

    pub(super) fn with_resources(mut self, resources: &'m Resources) -> Self {
        if !resources.names.is_empty() || resources.inputs.is_some() {
            self.resources = Some(resources);
        }
        self
    }

    fn resource_name(&self, name: &str) -> Option<&str> {
        if self.binders.iter().any(|(b, _)| b == name) {
            return None;
        }
        self.resources?.names.get(name).map(String::as_str)
    }

    /// The visit ID or row key and the optional gate used by an outcome match.
    fn visit(&self, name: &str, condition: Option<Expr>) -> Option<Expr> {
        let id = self.resources?.visits.get(name)?.clone();
        let span = id.span();
        let args = std::iter::once(id).chain(condition).collect();
        Some(Expr::Call(VISIT.into(), args, span))
    }

    /// The same substitution, and `map` into the bodies of the calls it
    /// meets: the component's own names, which a callee of the same
    /// component reads as its caller does.
    pub(super) fn into_calls(self, map: &'m BTreeMap<String, T>) -> Self {
        Subst {
            callee: Some(map),
            ..self
        }
    }

    /// Renamed values only: a call's head names a function, never these.
    pub(super) fn values(map: &'m BTreeMap<String, T>, records: &'m BTreeSet<String>) -> Self {
        Subst {
            calls: false,
            ..Self::new(map, records)
        }
    }

    /// File-level defaults cannot capture a component's local binders.
    pub(super) fn shadow(&mut self, name: &str) {
        if self.map.contains_key(name) {
            self.binders.push((name.to_owned(), None));
        }
    }

    pub(super) fn with_value_only(mut self, names: &'m BTreeSet<String>) -> Self {
        self.value_only = names;
        self
    }

    pub(super) fn with_kept(mut self, calls: &'m BTreeSet<crate::Span>) -> Self {
        self.kept = calls;
        self
    }

    /// The replacements, for a view's substitution (no binder is in force
    /// over a view: its binders are renamed apart, never entered).
    pub(super) fn map(&self) -> &'m BTreeMap<String, T> {
        debug_assert!(self.binders.is_empty());
        self.map
    }

    fn get(&self, name: &str) -> Option<Replacement<'_>> {
        for (bound, spelled) in self.binders.iter().rev() {
            if bound == name {
                return spelled.as_deref().map(Replacement::Name);
            }
        }
        self.map.get(name).map(SubstitutionValue::replacement)
    }

    /// A value binder protects call heads from prop substitution but cannot
    /// rename them. Freshening appends `@…`, retaining the authored name so
    /// later substitutions can preserve that protection.
    fn binds_call(&self, name: &str) -> bool {
        self.binders.iter().any(|(bound, _)| {
            bound == name
                || bound
                    .split_once('@')
                    .is_some_and(|(authored, _)| authored == name)
        })
    }

    fn free(&self) -> &BTreeSet<String> {
        self.free.get_or_init(|| {
            let mut out = BTreeSet::new();
            for value in self.map.values() {
                value.free_names(&mut out);
            }
            out
        })
    }

    fn introduced(&self, name: &str) -> bool {
        self.binders
            .iter()
            .any(|(_, spelled)| spelled.as_deref() == Some(name))
    }

    /// Enter a binder `var` whose scope mentions a name when `occurs` says
    /// so; returns the binder's spelling in the result. Renaming whenever a
    /// replacement mentions `var` is conservative and always correct.
    fn enter(&mut self, var: &str, occurs: &dyn Fn(&str) -> bool) -> String {
        let spelled = if self.free().contains(var) || self.introduced(var) {
            (1u32..)
                .map(|k| format!("{var}@{k}"))
                .find(|c| !occurs(c) && !self.free().contains(c) && !self.introduced(c))
                .expect("an unused binder name")
        } else {
            var.to_owned()
        };
        let renamed = (spelled != var).then(|| spelled.clone());
        self.binders.push((var.to_owned(), renamed));
        spelled
    }

    fn leave(&mut self) {
        self.binders.pop();
    }
}

/// Keep the request and continuation scopes separate when lifting a child.
/// A prop may be supplied by a root variable with the same name as either binder.
pub(super) fn subst_request(
    r: &super::ResourceDecl,
    s: &mut Subst<'_, Expr>,
) -> (Vec<Expr>, Option<crate::ResourcePages>) {
    let mut pages = r.pages.clone();
    if let Some(p) = &mut pages {
        p.cursor = s.enter(&p.cursor, &|n| r.args.iter().any(|a| occurs(a, n)));
    }
    let args = r.args.iter().map(|a| subst_expr(a, s)).collect();
    if let Some(p) = &mut pages {
        s.leave();
        p.page = s.enter(&p.page, &|n| occurs(&p.next, n));
        if let Some(prev) = &mut p.prev {
            *prev = s.enter(prev, &|n| occurs(&p.next, n));
        }
        p.next = subst_expr(&p.next, s);
        if p.prev.is_some() {
            s.leave();
        }
        s.leave();
    }
    (args, pages)
}

/// A resource moved into another component. An element of its list and the parameters of its
/// pages are renamed where a replacement has their name.
pub(super) fn subst_resource(r: &ResourceDecl, s: &mut Subst<'_, Expr>) -> ResourceDecl {
    let gate = r.gate.as_ref().map(|g| subst_expr(g, s));
    let each = r.each.as_ref().map(|each| {
        let list = subst_expr(&each.list, s);
        let read = r.args.iter().chain(&each.key);
        let item = s.enter(&each.item, &|n| read.clone().any(|e| occurs(e, n)));
        let key = each.key.as_ref().map(|k| subst_expr(k, s));
        ResourceEach {
            item,
            list,
            key,
            span: each.span,
        }
    });
    let (args, pages) = subst_request(r, s);
    if each.is_some() {
        s.leave();
    }
    let mut resource = ResourceDecl {
        args,
        pages,
        each,
        gate,
        ..r.clone()
    };
    if let Some(p) = &mut resource.placeholder {
        for arg in &mut p.args {
            *arg = subst_expr(arg, s);
        }
    }
    resource
}

/// An action moved into another component, with its calls of sibling actions renamed. A
/// parameter is renamed where a replacement has its name.
pub(super) fn subst_action(
    a: &Action,
    s: &mut Subst<'_, Expr>,
    names: &BTreeMap<String, String>,
) -> Action {
    fn calls(stmts: &mut [Stmt], names: &BTreeMap<String, String>) {
        for stmt in stmts {
            match stmt {
                // A host command stays one. `calls::ambiguous` refuses an action of its name.
                Stmt::Command { name, .. } if !crate::HOST_COMMANDS.contains(&name.as_str()) => {
                    if let Some(to) = names.get(name) {
                        name.clone_from(to);
                    }
                }
                Stmt::If {
                    then, otherwise, ..
                } => {
                    calls(then, names);
                    calls(otherwise, names);
                }
                Stmt::Match { some, none, .. } => {
                    calls(&mut some.1, names);
                    calls(none, names);
                }
                Stmt::MatchArms { arms, .. } => {
                    arms.iter_mut().for_each(|arm| calls(&mut arm.body, names))
                }
                _ => {}
            }
        }
    }
    let mut params = a.params.clone();
    for p in &mut params {
        p.name = s.enter(&p.name, &|n| {
            a.body.iter().any(|st| stmt_occurs(st, n))
                || a.requires.iter().any(|r| occurs(&r.expr, n))
                || a.params.iter().any(|p| p.name == n)
        });
    }
    let mut requires = a.requires.clone();
    for r in &mut requires {
        r.expr = subst_expr(&r.expr, s);
    }
    let mut body = subst_stmts(&a.body, s, names);
    calls(&mut body, names);
    for _ in &params {
        s.leave();
    }
    Action {
        name: a.name.clone(),
        params,
        requires,
        body,
        span: a.span,
    }
}

/// `e` with renamed locals substituted: every reference, but no call's name.
pub(super) fn renamed_locals(e: &Expr, map: &BTreeMap<String, String>) -> Expr {
    if map.is_empty() {
        return e.clone();
    }
    // No call's head is replaced here, so no record constructor need be known.
    let none = BTreeSet::new();
    let mut s = Subst::new(map, &none);
    s.calls = false;
    subst_expr(e, &mut s)
}

/// Substitute value identifiers in `e` using `map` (never rewriting call heads or
/// shadowed binders). Used for derive-hygiene template substitution in `a11y-merge`.
pub fn subst_values(e: &Expr, map: &BTreeMap<String, Expr>) -> Expr {
    if map.is_empty() {
        return e.clone();
    }
    let none = BTreeSet::new();
    let mut s = Subst::new(map, &none);
    s.calls = false;
    subst_expr(e, &mut s)
}

/// `e` with `map` substituted, for a one-off substitution; a call naming one
/// of `records` keeps its head.
#[cfg(test)]
pub(super) fn substituted<T: SubstitutionValue>(
    e: &Expr,
    map: &BTreeMap<String, T>,
    records: &BTreeSet<String>,
) -> Expr {
    if map.is_empty() {
        return e.clone();
    }
    subst_expr(e, &mut Subst::new(map, records))
}

/// When a component rebuilds a record from one input, forward its
/// fields directly. Only bypass reads of names. A computation can read
/// the clock or spend list steps, so keep its evaluation and any let
/// that shares it. Both constructors are checked at their own sites.
fn repack<T: SubstitutionValue>(e: &Expr, s: &Subst<'_, T>) -> Option<Expr> {
    fn read(arg: &Expr) -> Option<(&str, &str)> {
        let Expr::NamedArg(_, value, _) = arg else {
            return None;
        };
        let Expr::Member(base, field, _) = value.as_ref() else {
            return None;
        };
        let Expr::Ident(name, _) = base.as_ref() else {
            return None;
        };
        Some((name, field))
    }

    // Placement may already have bound the repeated input in a prop or derive.
    let (body, binding) = match e {
        Expr::Let {
            name, value, body, ..
        } => (body.as_ref(), Some((name, value.as_ref()))),
        _ => (e, None),
    };
    let fields = match body {
        Expr::Call(name, args, _) if s.records.contains(name) => args,
        Expr::RecordUpdate { fields, .. } => fields,
        _ => return None,
    };
    let (reader, _) = read(fields.first()?)?;
    let source = match binding {
        Some((bound, Expr::Ident(name, _))) if bound == reader => name.as_str(),
        None => reader,
        _ => return None,
    };
    let Replacement::Expr(input) = s.get(source)? else {
        return None;
    };
    // Typed expansion needs the input ascription and the shape recorded
    // at the original update span for Lean emission.
    let Expr::Call(shape, values, _) = input else {
        return None;
    };
    if !s.records.contains(shape) {
        return None;
    }
    let (target, span, update) = match body {
        Expr::Call(name, _, span) => (name, span, false),
        Expr::RecordUpdate { base, span, .. } if matches!(base.as_ref(), Expr::Ident(name, _) if name == reader) => {
            (shape, span, true)
        }
        _ => return None,
    };
    if !fields
        .iter()
        .skip(1)
        .all(|field| read(field).is_some_and(|(base, _)| base == reader))
    {
        return None;
    }
    let mut by_name = std::collections::HashMap::with_capacity(values.len());
    for (i, value) in values.iter().enumerate() {
        let Expr::NamedArg(key, expr, _) = value else {
            return None;
        };
        let mut root = expr.as_ref();
        while let Expr::Member(base, ..) = root {
            root = base;
        }
        if !matches!(root, Expr::Ident(..))
            || by_name.insert(key.as_str(), (Some(i), expr)).is_some()
        {
            return None;
        }
    }
    let mut args = if update {
        values.to_vec()
    } else {
        Vec::with_capacity(fields.len())
    };
    for field in fields.iter() {
        let Expr::NamedArg(name, _, at) = field else {
            return None;
        };
        let (_, key) = read(field)?;
        let arg = Expr::NamedArg(name.clone(), by_name.get(key)?.1.clone(), *at);
        if update {
            // Consume only the destination. A second write must reach the
            // duplicate field check, while a swap still reads the original value.
            let index = by_name.get_mut(name.as_str())?.0.take()?;
            args[index] = arg;
        } else {
            args.push(arg);
        }
    }
    Some(Expr::Call(target.clone(), args.into(), *span))
}

/// Substitute prop names by argument expressions. A curried handler
/// `prop(args)` where the prop's argument is an action `f` or `f(a…)`
/// becomes `f(a…, args)`.
pub(super) fn subst_expr<T: SubstitutionValue>(e: &Expr, s: &mut Subst<'_, T>) -> Expr {
    if s.map.is_empty() && s.binders.is_empty() {
        return e.clone();
    }
    if let Some(record) = repack(e, s) {
        return record;
    }
    match e {
        Expr::Ident(n, span) => match s.get(n) {
            // Renaming a child state does not move its reference to the use
            // site. Keep the expression's source span for diagnostics.
            Some(Replacement::Name(name)) => Expr::Ident(name.to_owned(), *span),
            Some(Replacement::Expr(r)) => r.clone(),
            None => e.clone(),
        },
        Expr::Call(n, args, span) => {
            if s.resources.is_some() && crate::scope::STATUS_CALLS.contains(&n.as_str()) {
                if let [Expr::Ident(target, target_span), rest @ ..] = args.as_slice() {
                    if let Some(lifted) = s.resource_name(target) {
                        let mut values = vec![Expr::Ident(lifted.to_owned(), *target_span)];
                        values.extend(rest.iter().map(|arg| subst_expr(arg, s)));
                        values.extend(s.visit(target, None));
                        return Expr::Call(n.clone(), values.into(), *span);
                    }
                }
            }
            let mut args: Vec<Expr> = if args.is_empty() {
                Vec::new()
            } else {
                args.iter().map(|a| subst_expr(a, s)).collect()
            };
            if n == "path" {
                let binding = super::routes::relative_path(&args).and_then(|key| s.get(key));
                if let Some(Replacement::Expr(Expr::Call(_, prefix, _))) = binding {
                    args.splice(..1, prefix.iter().cloned());
                }
            }
            // Named fields belong to a constructor even when an action prop shares its name.
            if !s.calls
                || matches!(args.first(), Some(Expr::NamedArg(..)))
                || s.value_only.contains(n)
                || s.binds_call(n)
                || s.kept.contains(span)
                || (s.records.contains(n)
                    && crate::scope::record_call(&args, false, || s.map.contains_key(n)))
            {
                return Expr::Call(n.clone(), args.into(), *span);
            }
            match s.get(n) {
                Some(Replacement::Name(f)) => Expr::Call(f.to_owned(), args.into(), *span),
                Some(Replacement::Expr(Expr::Call(f, first, _))) => {
                    let mut all = first.clone();
                    all.extend(args);
                    Expr::Call(f.clone(), all, *span)
                }
                // Types refuses a non-callable action binding at its supplier.
                // Keep that value instead of leaving an unknown callee here.
                Some(Replacement::Expr(value)) => value.clone(),
                _ => Expr::Call(n.clone(), args.into(), *span),
            }
        }
        Expr::Member(o, f, span) => Expr::Member(Box::new(subst_expr(o, s)), f.clone(), *span),
        Expr::RecordUpdate { base, fields, span } => Expr::RecordUpdate {
            base: Box::new(subst_expr(base, s)),
            fields: fields.iter().map(|a| subst_expr(a, s)).collect(),
            span: *span,
        },
        Expr::Typed(value, ty, span) => {
            Expr::Typed(Box::new(subst_expr(value, s)), ty.clone(), *span)
        }
        Expr::NamedArg(n, value, span) => {
            Expr::NamedArg(n.clone(), Box::new(subst_expr(value, s)), *span)
        }
        Expr::Some(x, span) => Expr::Some(Box::new(subst_expr(x, s)), *span),
        Expr::Unary(op, x, span) => Expr::Unary(*op, Box::new(subst_expr(x, s)), *span),
        Expr::Binary(op, a, b, span) => Expr::Binary(
            *op,
            Box::new(subst_expr(a, s)),
            Box::new(subst_expr(b, s)),
            *span,
        ),
        Expr::Ternary(a, b, c, span) => {
            let cond = subst_expr(a, s);
            // A use that chooses a size with a literal leaves only that size.
            let settled = sizing::is_choice(e).then(|| eval_const_bool(&cond));
            if let Some(yes) = settled.flatten() {
                return subst_expr(if yes { b } else { c }, s);
            }
            Expr::Ternary(
                Box::new(cond),
                Box::new(subst_expr(b, s)),
                Box::new(subst_expr(c, s)),
                *span,
            )
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            span,
        } => {
            let subject = Box::new(subst_expr(subject, s));
            let none = Box::new(subst_expr(none, s));
            let var = s.enter(var, &|name| occurs(some, name));
            let some = Box::new(subst_expr(some, s));
            s.leave();
            Expr::Match {
                subject,
                var,
                some,
                none,
                span: *span,
            }
        }
        Expr::ParseId {
            entity,
            carrier,
            expr,
            span,
        } => Expr::ParseId {
            entity: entity.clone(),
            carrier: *carrier,
            expr: Box::new(subst_expr(expr, s)),
            span: *span,
        },
        Expr::EnumVariant {
            enum_name,
            variant,
            args,
            span,
        } => Expr::EnumVariant {
            enum_name: enum_name.clone(),
            variant: variant.clone(),
            args: args.iter().map(|a| subst_expr(a, s)).collect(),
            span: *span,
        },
        Expr::OutcomeIs {
            subject,
            variant,
            span,
        } => {
            if let Expr::Ident(target, target_span) = subject.as_ref() {
                if let Some(lifted) = s.resource_name(target) {
                    return Expr::OutcomeIs {
                        subject: Box::new(Expr::Ident(lifted.to_owned(), *target_span)),
                        variant: *variant,
                        span: *span,
                    };
                }
            }
            Expr::OutcomeIs {
                subject: Box::new(subst_expr(subject, s)),
                variant: *variant,
                span: *span,
            }
        }
        Expr::EnumMatch {
            subject,
            outcome,
            arms,
            span,
        } => {
            let subject = Box::new(subst_expr(subject, s));
            let outcome = outcome.as_ref().map(|o| subst_outcome_subject(o, s));
            let arms = arms
                .iter()
                .map(|arm| {
                    let (pattern, entered) = subst_pattern(&arm.pattern, s, &|n| {
                        occurs(&arm.body, n) || arm.pattern.bindings().iter().any(|q| q == n)
                    });
                    let body = subst_expr(&arm.body, s);
                    for _ in 0..entered {
                        s.leave();
                    }
                    EnumMatchArm {
                        pattern,
                        body,
                        span: arm.span,
                    }
                })
                .collect();
            Expr::EnumMatch {
                subject,
                outcome,
                arms,
                span: *span,
            }
        }
        Expr::Let {
            name,
            value,
            body,
            span,
        } => {
            let value = Box::new(subst_expr(value, s));
            let name = s.enter(name, &|n| occurs(body, n));
            let body = Box::new(subst_expr(body, s));
            s.leave();
            Expr::Let {
                name,
                value,
                body,
                span: *span,
            }
        }
        Expr::Arrow { params, body, span } => {
            let spelled: Vec<String> = params
                .iter()
                .map(|p| s.enter(p, &|n| occurs(body, n) || params.iter().any(|q| q == n)))
                .collect();
            let body = Box::new(subst_expr(body, s));
            for _ in params {
                s.leave();
            }
            Expr::Arrow {
                params: spelled,
                body,
                span: *span,
            }
        }
        Expr::Template(parts, span) => Expr::Template(
            parts
                .iter()
                .map(|p| match p {
                    TemplatePart::Text(t) => TemplatePart::Text(t.clone()),
                    TemplatePart::Expr(x) => TemplatePart::Expr(subst_expr(x, s)),
                })
                .collect(),
            *span,
        ),
        Expr::List(items, span) => {
            Expr::List(items.iter().map(|x| subst_expr(x, s)).collect(), *span)
        }
        Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(_) | Expr::Hole(_) => {
            e.clone()
        }
    }
}

pub(super) fn subst_outcome_subject<T: SubstitutionValue>(
    o: &OutcomeSubject,
    s: &mut Subst<'_, T>,
) -> Box<OutcomeSubject> {
    // A lifted route resource by its lifted name; otherwise the name the
    // subject itself is renamed to, so a child's own mutation or resource
    // matched by outcome names the root row its use owns (`saved#2`).
    let name = match s.resource_name(&o.name) {
        Some(lifted) => lifted.to_owned(),
        None => match s.get(&o.name) {
            Some(Replacement::Name(name)) => name.to_owned(),
            Some(Replacement::Expr(Expr::Ident(name, _))) => name.clone(),
            _ => o.name.clone(),
        },
    };
    let gate = o.gate.as_deref().map(|g| subst_expr(g, s));
    let visit = match s.resource_name(&o.name) {
        Some(_) => s.visit(&o.name, gate.clone()),
        None => None,
    };
    Box::new(OutcomeSubject {
        name,
        is_mutation: o.is_mutation,
        gate: visit.or(gate).map(Box::new),
    })
}

fn subst_pattern<T: SubstitutionValue>(
    pattern: &MatchPattern,
    s: &mut Subst<'_, T>,
    occurs_fn: &dyn Fn(&str) -> bool,
) -> (MatchPattern, usize) {
    match pattern {
        MatchPattern::Variant {
            qualifier,
            variant,
            bindings,
        } => {
            let mut entered = 0;
            let new_bindings = bindings
                .iter()
                .map(|b| {
                    if b == "_" {
                        b.clone()
                    } else {
                        entered += 1;
                        s.enter(b, occurs_fn)
                    }
                })
                .collect();
            (
                MatchPattern::Variant {
                    qualifier: qualifier.clone(),
                    variant: variant.clone(),
                    bindings: new_bindings,
                },
                entered,
            )
        }
        MatchPattern::StrLits(lits) => (MatchPattern::StrLits(lits.clone()), 0),
        MatchPattern::Wildcard => (MatchPattern::Wildcard, 0),
    }
}

/// A command's argument with `s` applied. `then=` keeps the action it names, a sibling by its
/// lifted name: a value of the same name does not hide it.
pub(super) fn subst_command_arg<T: SubstitutionValue>(
    arg: &Expr,
    s: &mut Subst<'_, T>,
    names: &BTreeMap<String, String>,
) -> Expr {
    match arg {
        Expr::NamedArg(n, callee, at) if n == "then" => {
            Expr::NamedArg(n.clone(), Box::new(subst_callee(callee, s, names)), *at)
        }
        _ => subst_expr(arg, s),
    }
}

fn subst_callee<T: SubstitutionValue>(
    e: &Expr,
    s: &mut Subst<'_, T>,
    names: &BTreeMap<String, String>,
) -> Expr {
    let (name, held, at) = match e {
        Expr::Ident(name, at) => (name, [].as_slice(), at),
        Expr::Call(name, held, at) => (name, held.as_slice(), at),
        _ => return subst_expr(e, s),
    };
    let held = held.iter().map(|a| subst_expr(a, s)).collect();
    Expr::Call(names.get(name).unwrap_or(name).clone(), held, *at)
}

/// A child action's body, its names substituted: assignment targets renamed
/// with `names`, expressions through `s` (props, injects, renamed states
/// and actions, derives as expressions). A `let` binds for the rest of its
/// block (LLP 1035.005.000 D2) and is renamed apart, as a `match` binding
/// is, when a replacement mentions its name.
pub(super) fn subst_stmts(
    stmts: &[Stmt],
    s: &mut Subst<'_, Expr>,
    names: &BTreeMap<String, String>,
) -> Vec<Stmt> {
    let mut lets = 0;
    let out = stmts
        .iter()
        .enumerate()
        .map(|(i, st)| match st {
            Stmt::Let { name, expr, span } => {
                let expr = subst_expr(expr, s);
                let rest = &stmts[i + 1..];
                let name = s.enter(name, &|n| rest.iter().any(|st| stmt_occurs(st, n)));
                lets += 1;
                Stmt::Let {
                    name,
                    expr,
                    span: *span,
                }
            }
            Stmt::Assign { target, expr, span } => Stmt::Assign {
                target: names.get(target).cloned().unwrap_or_else(|| target.clone()),
                expr: subst_expr(expr, s),
                span: *span,
            },
            Stmt::Command { name, args, span } => Stmt::Command {
                name: name.clone(),
                args: args
                    .iter()
                    .map(|a| subst_command_arg(a, s, names))
                    .collect(),
                span: *span,
            },
            Stmt::Send {
                target,
                source,
                args,
                key,
                span,
            } => Stmt::Send {
                key: key.as_ref().map(|arg| subst_expr(arg, s)),
                // A component-owned mutation sends to its use's own row.
                target: names.get(target).cloned().unwrap_or_else(|| target.clone()),
                source: source.clone(),
                args: args.iter().map(|a| subst_expr(a, s)).collect(),
                span: *span,
            },
            Stmt::Refresh { .. } | Stmt::More { .. } | Stmt::Retry { .. } => {
                let owner = match st {
                    Stmt::Refresh {
                        target, all: false, ..
                    }
                    | Stmt::Retry { target, .. } => (s.resources)
                        .and_then(|resources| resources.visits.get(target))
                        .cloned(),
                    _ => None,
                };
                let mut st = st.rename_resource(|target| {
                    if let Some(lifted) = s.resource_name(target) {
                        lifted.to_owned()
                    } else {
                        match s.get(target) {
                            Some(Replacement::Name(name)) => name.to_owned(),
                            Some(Replacement::Expr(Expr::Ident(name, _))) => name.clone(),
                            _ => target.to_owned(),
                        }
                    }
                });
                if let Stmt::Refresh { visit, .. } | Stmt::Retry { visit, .. } = &mut st {
                    *visit = match visit.take() {
                        Some(e) => Some(subst_expr(&e, s)),
                        None => owner,
                    };
                }
                st
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                span,
            } => Stmt::If {
                cond: subst_expr(cond, s),
                then: subst_stmts(then, s, names),
                otherwise: subst_stmts(otherwise, s, names),
                span: *span,
            },
            Stmt::Match {
                subject,
                some,
                none,
                span,
            } => {
                let subject = subst_expr(subject, s);
                let none = subst_stmts(none, s, names);
                let var = s.enter(&some.0, &|name| {
                    some.1.iter().any(|st| stmt_occurs(st, name))
                });
                let body = subst_stmts(&some.1, s, names);
                s.leave();
                Stmt::Match {
                    subject,
                    some: (var, body),
                    none,
                    span: *span,
                }
            }
            Stmt::MatchArms {
                subject,
                outcome,
                arms,
                span,
            } => {
                let subject = subst_expr(subject, s);
                let outcome = outcome.as_ref().map(|o| subst_outcome_subject(o, s));
                let arms = arms
                    .iter()
                    .map(|arm| {
                        let (pattern, entered) = subst_pattern(&arm.pattern, s, &|n| {
                            arm.body.iter().any(|st| stmt_occurs(st, n))
                                || arm.pattern.bindings().iter().any(|q| q == n)
                        });
                        let body = subst_stmts(&arm.body, s, names);
                        for _ in 0..entered {
                            s.leave();
                        }
                        StmtMatchArm {
                            pattern,
                            body,
                            span: arm.span,
                        }
                    })
                    .collect();
                Stmt::MatchArms {
                    subject,
                    outcome,
                    arms,
                    span: *span,
                }
            }
            // The arguments, and the parameters' `let`s that bind them, are
            // the caller's expressions. The rest of the body is the callee's,
            // closed over the caller's names (LLP 1089 D2), so a
            // substitution of those stops at the `let`s; lifting carries the
            // component's own names on into it.
            Stmt::Call {
                action,
                args,
                body,
                authored,
                curried,
                binding,
                span,
            } => {
                let params = args.len().min(body.len());
                let mut inner: Vec<Stmt> = body[..params]
                    .iter()
                    .map(|st| match st {
                        Stmt::Let { name, expr, span } => Stmt::Let {
                            name: name.clone(),
                            expr: subst_expr(expr, s),
                            span: *span,
                        },
                        other => other.clone(),
                    })
                    .collect();
                match s.callee {
                    Some(map) => {
                        let mut deep = Subst::new(map, s.records)
                            .with_value_only(s.value_only)
                            .into_calls(map);
                        deep.resources = s.resources;
                        deep.calls = s.calls;
                        inner.extend(subst_stmts(&body[params..], &mut deep, names));
                    }
                    None => inner.extend(body[params..].iter().cloned()),
                }
                Stmt::Call {
                    action: names.get(action).cloned().unwrap_or_else(|| action.clone()),
                    args: args.iter().map(|a| subst_expr(a, s)).collect(),
                    body: inner,
                    authored: *authored,
                    curried: *curried,
                    binding: *binding,
                    span: *span,
                }
            }
        })
        .collect();
    for _ in 0..lets {
        s.leave();
    }
    out
}

/// Add the names free in `e` (a call's head included: substitution
/// replaces it too), skipping those `bound` holds.
fn free_names(e: &Expr, bound: &mut Vec<String>, out: &mut BTreeSet<String>) {
    if let Expr::Ident(n, _) | Expr::Call(n, _, _) = e {
        if !bound.contains(n) {
            out.insert(n.clone());
        }
    }
    for (child, binds) in e.scoped_operands() {
        let depth = bound.len();
        bound.extend(binds.iter().map(String::from));
        free_names(child, bound, out);
        bound.truncate(depth);
    }
}

/// Whether `name` is written anywhere in `e`, free or bound.
fn occurs(e: &Expr, name: &str) -> bool {
    let here = match e {
        Expr::Ident(n, _) | Expr::Call(n, _, _) => n == name,
        _ => false,
    };
    here || e
        .scoped_operands()
        .any(|(child, binds)| binds.contains(name) || occurs(child, name))
}

pub(super) fn stmt_occurs(st: &Stmt, name: &str) -> bool {
    match st {
        Stmt::Assign { target, expr, .. } => target == name || occurs(expr, name),
        Stmt::Let { name: n, expr, .. } => n == name || occurs(expr, name),
        Stmt::Command { args, .. } | Stmt::Send { args, .. } => {
            args.iter().chain(st.send_key()).any(|a| occurs(a, name))
        }
        Stmt::Call { args, body, .. } => {
            args.iter().any(|a| occurs(a, name)) || body.iter().any(|s| stmt_occurs(s, name))
        }
        Stmt::Refresh { visit, .. } | Stmt::Retry { visit, .. } => {
            visit.as_ref().is_some_and(|e| occurs(e, name))
        }
        Stmt::More { .. } => false,
        Stmt::If {
            cond,
            then,
            otherwise,
            ..
        } => {
            occurs(cond, name)
                || then.iter().any(|s| stmt_occurs(s, name))
                || otherwise.iter().any(|s| stmt_occurs(s, name))
        }
        Stmt::Match {
            subject,
            some,
            none,
            ..
        } => {
            some.0 == name
                || occurs(subject, name)
                || some.1.iter().any(|s| stmt_occurs(s, name))
                || none.iter().any(|s| stmt_occurs(s, name))
        }
        Stmt::MatchArms {
            subject,
            outcome,
            arms,
            ..
        } => {
            occurs(subject, name)
                || outcome
                    .as_ref()
                    .and_then(|o| o.gate.as_ref())
                    .is_some_and(|g| occurs(g, name))
                || arms.iter().any(|arm| {
                    arm.pattern.bindings().iter().any(|b| b == name)
                        || arm.body.iter().any(|s| stmt_occurs(s, name))
                })
        }
    }
}
