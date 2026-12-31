//! LLP 1172.013 Q9: reads see the snapshot; a read after an effective write
//! is refused, directly or through transitive derive dependencies and calls.
//! Statements run in order, reading each right side before recording its
//! write. Branches leave the union of their writes. Only an unchanged value
//! or paths proved exclusive by an unchanged discriminator are exempt.

use super::sends::{exclusive, forget_where, scoped_facts, Guard};
use super::{AnalyzeError, Related};
use contract_syntax::inline::{
    calls::{field_choice, self_update, shown},
    Expanded,
};
use contract_syntax::scope::{dial_read, DIAL_SLOT};
use contract_syntax::{
    BinOp, Component, Expr, File, Span, Stmt, BOUND_DIALOG_CLOSE, BOUND_DIALOG_SET,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
struct Write<'a> {
    span: Span,
    guard: Guard,
    calls: Vec<(&'a str, Span)>,
    fields: Option<BTreeSet<&'a str>>,
    block: &'a [Stmt],
}
type Written<'a> = BTreeMap<&'a str, Vec<Write<'a>>>;
/// The calls that lead to each stale read and the assignment before it.
type Paths = BTreeMap<(Span, Span), BTreeSet<Vec<Span>>>;

struct Walk<'a> {
    derives: &'a BTreeMap<&'a str, &'a contract_syntax::Binding>,
    dependencies: &'a BTreeMap<&'a str, BTreeSet<&'a str>>,
    slots: &'a BTreeSet<&'a str>,
    action: &'a str,
    calls: Vec<(&'a str, Span)>,
    /// The blocks around the statement. A `let` in one of them is in scope.
    blocks: Vec<&'a [Stmt]>,
    binders: Vec<(&'a str, Span)>,
    statement: Span,
    updating: Option<&'a str>,
    /// The state that the action's own statement assigns.
    assigning: Option<&'a str>,
    /// Substituted child derives retain their declaration spans.
    origins: &'a BTreeMap<Span, String>,
    uses: &'a BTreeMap<(Span, Span), Span>,
    out: &'a mut Vec<AnalyzeError>,
    paths: &'a mut Paths,
    derived: Vec<(&'a str, Option<&'a str>, Option<Span>, Guard)>,
    #[cfg(test)]
    fault: Fault,
}

impl<'a> Walk<'a> {
    fn block(
        &mut self,
        stmts: &'a [Stmt],
        guard: &mut Guard,
        written: &mut Written<'a>,
        bound: &mut Vec<&'a str>,
    ) {
        self.sequence(stmts, stmts, guard, written, bound);
    }

    fn sequence(
        &mut self,
        block: &'a [Stmt],
        stmts: &'a [Stmt],
        guard: &mut Guard,
        written: &mut Written<'a>,
        bound: &mut Vec<&'a str>,
    ) {
        let depth = bound.len();
        let bind_depth = self.binders.len();
        self.blocks.push(block);
        for stmt in stmts {
            self.statement = stmt.span();
            self.updating = None;
            self.assigning = match stmt {
                Stmt::Assign { target, .. } if self.calls.is_empty() => Some(target),
                _ => None,
            };
            self.derived.clear();
            match stmt {
                Stmt::Let { name, expr, span } => {
                    self.reads(expr, guard, written, bound, None, &[], None);
                    bound.push(name);
                    self.binders.push((name, *span));
                }
                Stmt::Assign { target, expr, span } => {
                    #[cfg(test)]
                    if self.fault == Fault::BeforeWrite {
                        written.entry(target).or_default().push(Write {
                            span: *span,
                            guard: guard.clone(),
                            calls: self.calls.clone(),
                            fields: None,
                            block,
                        });
                    }
                    let fields = if let Some((base, args)) = self_update(target, expr, |n| {
                        self.slots.contains(n) && !bound.contains(&n)
                    }) {
                        self.updating = Some(target);
                        let names = args
                            .iter()
                            .map(|arg| {
                                let Expr::NamedArg(name, ..) = arg else {
                                    unreachable!()
                                };
                                name.as_str()
                            })
                            .collect();
                        // The implicit copy is shared only within one straight-line block.
                        // Authored values still read the snapshot at their own sites.
                        let conflict = |w: &&Write<'_>| {
                            let disjoint = std::ptr::eq(w.block, block)
                                && w.fields.as_ref().is_some_and(|fs| fs.is_disjoint(&names));
                            !disjoint && !exclusive(&w.guard, guard)
                        };
                        if let Some(w) = written
                            .get(target.as_str())
                            .and_then(|ws| ws.iter().rev().find(conflict))
                        {
                            self.report(target, base.span(), w, &[]);
                        }
                        for arg in args {
                            self.reads(arg, guard, written, bound, None, &[], None);
                        }
                        Some(names)
                    } else {
                        self.reads(expr, guard, written, bound, None, &[], None);
                        None
                    };
                    // A bound dialog clears its item, then runs the authored close action,
                    // which reads the item from before and can assign the next one.
                    if self.calls.is_empty() && self.action.contains(BOUND_DIALOG_CLOSE) {
                        continue;
                    }
                    // Assigning the snapshot value to itself cannot change any read.
                    if matches!(expr, Expr::Ident(n, _) if n == target && !bound.contains(&n.as_str()))
                    {
                        continue;
                    }
                    // Changed discriminators cannot prove exclusion under both rules.
                    let changed = |name: &str| name == target || self.derives.contains_key(name);
                    forget_where(guard, changed);
                    for w in written.values_mut().flatten() {
                        forget_where(&mut w.guard, changed);
                    }
                    written.entry(target).or_default().push(Write {
                        span: *span,
                        guard: guard.clone(),
                        calls: self.calls.clone(),
                        fields,
                        block,
                    });
                }
                Stmt::Command { args, .. } | Stmt::Send { args, .. } => {
                    for e in args.iter().chain(stmt.send_key()) {
                        self.reads(e, guard, written, bound, None, &[], None);
                    }
                }
                Stmt::Refresh { .. } | Stmt::More { .. } | Stmt::Retry { .. } => {}
                Stmt::Call {
                    action, body, span, ..
                } => {
                    self.calls.push((action, *span));
                    #[cfg(test)]
                    let saved = written.clone();
                    self.sequence(block, body, guard, written, bound);
                    #[cfg(test)]
                    if self.fault == Fault::CalledWrite {
                        *written = saved;
                    }
                    self.calls.pop();
                }
                Stmt::If {
                    cond,
                    then,
                    otherwise,
                    ..
                } => {
                    // A condition is a read even when a write's guard decides
                    // its snapshot result (a chain of phases).
                    self.reads(cond, guard, written, bound, None, &[], None);
                    let held = scoped_facts(cond, &self.binders);
                    let mut other = written.clone();
                    let mut outer = guard.clone();
                    // The conditions around this one can rule its first branch out.
                    let runs = !exclusive(guard, &held);
                    let mut inner = guard.clone();
                    inner.extend(held);
                    let choice =
                        field_choice(stmt, |n| self.slots.contains(n) && !bound.contains(&n))
                            .is_some();
                    if runs {
                        self.sequence(
                            if choice { block } else { then },
                            then,
                            &mut inner,
                            written,
                            bound,
                        );
                    }
                    self.sequence(
                        if choice { block } else { otherwise },
                        otherwise,
                        &mut outer,
                        &mut other,
                        bound,
                    );
                    merge(written, other);
                    guard.retain(|f| inner.contains(f) && outer.contains(f));
                }
                Stmt::Match {
                    subject,
                    some,
                    none,
                    span,
                } => {
                    self.reads(subject, guard, written, bound, None, &[], None);
                    let mut other = written.clone();
                    let (mut a, mut b) = (guard.clone(), guard.clone());
                    self.binders.push((&some.0, *span));
                    bound.push(&some.0);
                    self.block(&some.1, &mut a, written, bound);
                    bound.pop();
                    self.binders.pop();
                    self.block(none, &mut b, &mut other, bound);
                    merge(written, other);
                    guard.retain(|f| a.contains(f) && b.contains(f));
                }
                Stmt::MatchArms {
                    subject,
                    outcome,
                    arms,
                    ..
                } => {
                    self.reads(subject, guard, written, bound, None, &[], None);
                    if let Some(o) = outcome {
                        if let Some(g) = &o.gate {
                            self.reads(g, guard, written, bound, None, &[], None);
                        }
                    }
                    let base_written = written.clone();
                    let mut common_guard = guard.clone();
                    for (idx, arm) in arms.iter().enumerate() {
                        let mut arm_guard = guard.clone();
                        let mut arm_written = if idx == 0 {
                            std::mem::take(written)
                        } else {
                            base_written.clone()
                        };
                        let bd = bound.len();
                        let bnd = self.binders.len();
                        for b in arm.pattern.bindings().iter().filter(|b| b.as_str() != "_") {
                            self.binders.push((b.as_str(), arm.span));
                            bound.push(b.as_str());
                        }
                        self.block(&arm.body, &mut arm_guard, &mut arm_written, bound);
                        bound.truncate(bd);
                        self.binders.truncate(bnd);
                        if idx == 0 {
                            *written = arm_written;
                            common_guard = arm_guard;
                        } else {
                            merge(written, arm_written);
                            common_guard.retain(|f| arm_guard.contains(f));
                        }
                    }
                    *guard = common_guard;
                }
            }
        }
        self.blocks.pop();
        bound.truncate(depth);
        self.binders.truncate(bind_depth);
    }

    #[allow(clippy::too_many_arguments)]
    fn reads(
        &mut self,
        e: &'a Expr,
        guard: &Guard,
        written: &Written<'a>,
        bound: &mut Vec<&'a str>,
        site: Option<Span>,
        path: &[String],
        field: Option<&'a str>,
    ) {
        if written.is_empty() {
            return;
        }
        let mut path = Cow::Borrowed(path);
        let mut site = site;
        if let Some(name) = self.origins.get(&e.span()) {
            if !path.contains(name) {
                path.to_mut().push(name.clone());
                site = site
                    .or_else(|| self.uses.get(&(self.statement, e.span())).copied())
                    .or(Some(self.statement));
            }
        }
        match e {
            Expr::Ident(n, at) if !bound.contains(&n.as_str()) => {
                if let Some(d) = self.derives.get(n.as_str()).copied() {
                    #[cfg(test)]
                    if self.fault == Fault::DeriveChain && !path.is_empty() {
                        return;
                    }
                    let at = site.or(Some(*at));
                    let slots = &self.dependencies[n.as_str()];
                    let writes = || slots.iter().filter_map(|n| written.get(n)).flatten();
                    if writes().next().is_none() {
                        return;
                    }
                    // Nested guards can only exclude more writes. Reuse a read
                    // when all writes to its dependencies are equally possible.
                    let same = |g: &Guard| {
                        g == guard
                            || writes()
                                .all(|w| exclusive(&w.guard, g) == exclusive(&w.guard, guard))
                    };
                    if self.derived.iter().any(|(name, f, s, g)| {
                        *name == d.name && *f == field && *s == at && same(g)
                    }) {
                        return;
                    }
                    self.derived.push((&d.name, field, at, guard.clone()));
                    path.to_mut().push(d.name.clone());
                    let binders = std::mem::take(&mut self.binders);
                    self.reads(&d.expr, guard, written, &mut Vec::new(), at, &path, field);
                    self.binders = binders;
                } else if self.slots.contains(n.as_str()) {
                    let stale = |w: &&Write<'_>| {
                        let exclusive_path = exclusive(&w.guard, guard);
                        #[cfg(test)]
                        let exclusive_path = exclusive_path && self.fault != Fault::Exclusive;
                        !exclusive_path
                            && !field.is_some_and(|f| {
                                w.fields.as_ref().is_some_and(|fs| !fs.contains(f))
                            })
                    };
                    if let Some(w) = written
                        .get(n.as_str())
                        .and_then(|ws| ws.iter().rev().find(stale))
                    {
                        self.report(n, site.unwrap_or(*at), w, &path);
                    }
                }
            }
            Expr::Member(inner, name, _) => {
                self.reads(inner, guard, written, bound, site, &path, Some(name))
            }
            // The status is settled, but its key can read a slot written by this action.
            Expr::Call(name, args, _)
                if matches!(name.as_str(), "pending" | "failed" | "failure" | "current") =>
            {
                if let Some(key) = args.get(1) {
                    self.reads(key, guard, written, bound, site, &path, None);
                }
            }
            Expr::Binary(BinOp::And, a, b, _) => {
                self.reads(a, guard, written, bound, site, &path, None);
                let mut held = guard.clone();
                held.extend(scoped_facts(a, &self.binders));
                self.reads(b, &held, written, bound, site, &path, None);
            }
            Expr::Ternary(c, a, b, _) => {
                self.reads(c, guard, written, bound, site, &path, None);
                let mut held = guard.clone();
                held.extend(scoped_facts(c, &self.binders));
                self.reads(a, &held, written, bound, site, &path, field);
                self.reads(b, guard, written, bound, site, &path, field);
            }
            _ => {
                for (inner, binds) in e.scoped_operands() {
                    let depth = bound.len();
                    bound.extend(binds.iter());
                    let bind_depth = self.binders.len();
                    self.binders.extend(binds.iter().map(|n| (n, e.span())));
                    self.reads(inner, guard, written, bound, site, &path, None);
                    bound.truncate(depth);
                    self.binders.truncate(bind_depth);
                }
            }
        }
    }

    fn report(&mut self, slot: &str, at: Span, w: &Write<'a>, path: &[String]) {
        let calls = w.calls.iter().chain(&self.calls).map(|c| c.1).collect();
        let paths = self.paths.entry((at, w.span)).or_default();
        if !paths.insert(calls) || paths.len() > 1 {
            return;
        }
        if let Some(name) = slot.strip_prefix(DIAL_SLOT) {
            let read = dial_read(name);
            let set = w.calls.last().map_or(w.span, |c| c.1);
            let holder = shown(self.action);
            self.out.push(AnalyzeError {
                id: "analyze-read-after-assign",
                span: at,
                // The action that stores the value has the span of the dial's line.
                related: vec![
                    Related {
                        span: w.span,
                        note: format!("`{name}` is declared here"),
                    },
                    Related {
                        span: set,
                        note: format!("`{name}` is set here"),
                    },
                ],
                message: format!(
                    "`{read}` is read here after `setDial` sets it at line {}. Every read sees \
                     the value from before the action. For the new value, read what you gave \
                     `setDial`. For the old value, write `let was = {read}` at the start of \
                     `{holder}` and read `was` here.",
                    set.line,
                ),
            });
            return;
        }
        let combining = self.updating == Some(slot);
        let again = self.assigning == Some(slot);
        let slot = shown(slot);
        // An assignment to a dialog's bound item calls a generated action. The author wrote no call.
        let authored = |calls: &[(&'a str, Span)]| match calls {
            [calls @ .., (last, _)] if last.contains(BOUND_DIALOG_SET) => calls.to_vec(),
            _ => calls.to_vec(),
        };
        let (wrote, reads) = (authored(&w.calls), authored(&self.calls));
        if wrote.len() < w.calls.len()
            && w.calls.last().map(|c| c.0) == self.calls.last().map(|c| c.0)
        {
            self.out.push(AnalyzeError {
                id: "analyze-read-after-assign",
                span: at,
                related: vec![Related {
                    span: w.span,
                    note: format!("`{slot}` is assigned here"),
                }],
                message: format!(
                    "`{slot}` opens a dialog, so an action can assign it once, and line {} \
                     assigns it first. Choose the item with `let next = …` and write \
                     `{slot} = next` once.",
                    w.span.line,
                ),
            });
            return;
        }
        let via = reads
            .iter()
            .map(|(n, _)| format!("action `{}`", shown(n)))
            .chain(path.iter().map(|n| format!("derive `{n}`")))
            .collect::<Vec<_>>();
        let via = if via.is_empty() {
            String::new()
        } else {
            format!(" through {}", via.join(" → "))
        };
        let mut related = vec![Related {
            span: w.span,
            note: format!("`{slot}` is assigned here"),
        }];
        for (n, span) in wrote.iter().chain(&reads) {
            if !related.iter().any(|r| r.span == *span) {
                related.push(Related {
                    span: *span,
                    note: format!("called action `{}`", shown(n)),
                });
            }
        }
        // The innermost action that reaches both the write and the read holds the binding.
        let common = wrote.iter().zip(&reads);
        let common = common.take_while(|(a, b)| a == b).count();
        let chain = |calls: &[(&str, Span)]| {
            let names = calls.iter().map(|(n, _)| format!("`{}`", shown(n)));
            names.collect::<Vec<_>>().join(" → ")
        };
        let (writer, reader) = (&wrote[common..], chain(&reads[common..]));
        let holder = shown(reads[..common].last().map_or(self.action, |c| c.0));
        let assigner = shown(wrote.last().map_or(self.action, |c| c.0));
        // A child derive is shown under its component, which its own actions leave out.
        let derive = path.first().map(|n| n.rsplit('.').next().unwrap_or(n));
        let value = match w.fields {
            Some(_) => format!("{slot} with {{ … }}"),
            None => "…".to_owned(),
        };
        // A `let` beside a write in a branch is out of scope after the branch.
        let branched = !self.blocks.iter().any(|b| std::ptr::eq(*b, w.block));
        let (value, above) = if branched {
            (format!("COND ? {value} : {slot}"), " above the branch")
        } else {
            (value, "")
        };
        let bind = match writer.first() {
            Some((first, _)) => format!(
                "write `let next = {value}` in `{holder}` before it calls `{}`, pass `next` to {} for `{slot} = next`",
                shown(first),
                chain(writer)
            ),
            None => format!("write `let next = {value}` and `{slot} = next` in `{holder}`{above}"),
        };
        let (pass, next) = if reader.is_empty() {
            (", and".to_owned(), "`next`")
        } else {
            let pass = format!(", pass `next` to {reader} as an argument and");
            (pass, "the argument")
        };
        let read = match derive {
            Some(d) => format!("compute `{d}` from {next}"),
            None => format!("read {next}"),
        };
        let old = if reader.is_empty() {
            " and read `was`"
        } else {
            ", pass `was` the same way and read the argument"
        };
        // Every read sees the same values, so an assignment can follow the lines that read. Two
        // assignments of one state, or two calls of one action, stay in the wrong order.
        let same_call = writer
            .first()
            .is_some_and(|(first, _)| reads.get(common).is_some_and(|(read, _)| read == first));
        let below = if branched || again || same_call {
            String::new()
        } else {
            let line = writer.first().map_or(w.span, |(_, at)| *at).line;
            let read = derive.unwrap_or(slot);
            format!("move line {line} below the lines that read `{read}`, or ")
        };
        let hint = if w.fields.is_some() && combining {
            " To combine field edits, list them in a single `with`."
        } else {
            ""
        };
        let message = format!(
            "`{slot}` is read here{via} after action `{assigner}` assigns it at line {}. \
             Every read sees the value from before the action. \
             For the new value, {bind}{pass} {read} here. \
             For the old value, {below}write `let was = {}` at the start of `{holder}`{old} here.{hint}",
            w.span.line,
            derive.unwrap_or(slot),
        );
        self.out.push(AnalyzeError {
            id: "analyze-read-after-assign",
            span: at,
            related,
            message,
        });
    }
}

fn merge<'a>(into: &mut Written<'a>, from: Written<'a>) {
    for (slot, ws) in from {
        let have = into.entry(slot).or_default();
        // Both arms inherit writes in order. Either arm can still change a guard.
        for (i, w) in ws.into_iter().enumerate() {
            let same = |x: &Write<'_>| x.span == w.span && x.guard == w.guard && x.calls == w.calls;
            if !have.get(i).is_some_and(same) && !have.iter().any(same) {
                have.push(w);
            }
        }
    }
}

/// Original child-derive reads: expanded expressions retain declaration ranges.
/// This records provenance only; the statement walk decides whether a read is stale.
fn provenance(file: &File) -> (BTreeMap<Span, String>, BTreeMap<(Span, Span), Span>) {
    fn expr(e: &Expr, stmt: Span, c: &Component, uses: &mut BTreeMap<(Span, Span), Span>) {
        if let Expr::Ident(n, at) = e {
            if let Some(d) = c.derives.iter().find(|d| d.name == *n) {
                uses.insert((stmt, d.expr.span()), *at);
            }
        }
        for (e, _) in e.scoped_operands() {
            expr(e, stmt, c, uses);
        }
    }
    fn block(stmts: &[Stmt], c: &Component, uses: &mut BTreeMap<(Span, Span), Span>) {
        for s in stmts {
            match s {
                Stmt::Let { expr: e, .. } | Stmt::Assign { expr: e, .. } => {
                    expr(e, s.span(), c, uses)
                }
                Stmt::Send { args, .. } | Stmt::Command { args, .. } => {
                    for e in args.iter().chain(s.send_key()) {
                        expr(e, s.span(), c, uses);
                    }
                }
                Stmt::If {
                    cond,
                    then,
                    otherwise,
                    ..
                } => {
                    expr(cond, s.span(), c, uses);
                    block(then, c, uses);
                    block(otherwise, c, uses);
                }
                Stmt::Match {
                    subject,
                    some,
                    none,
                    ..
                } => {
                    expr(subject, s.span(), c, uses);
                    block(&some.1, c, uses);
                    block(none, c, uses);
                }
                Stmt::MatchArms {
                    subject,
                    outcome,
                    arms,
                    ..
                } => {
                    expr(subject, s.span(), c, uses);
                    if let Some(o) = outcome {
                        if let Some(g) = &o.gate {
                            expr(g, s.span(), c, uses);
                        }
                    }
                    for arm in arms {
                        block(&arm.body, c, uses);
                    }
                }
                Stmt::Call { body, .. } => block(body, c, uses),
                Stmt::Refresh { .. } | Stmt::More { .. } | Stmt::Retry { .. } => {}
            }
        }
    }
    let mut origins = BTreeMap::new();
    let mut uses = BTreeMap::new();
    for c in file
        .components
        .iter()
        .skip(1)
        .filter(|c| !c.derives.is_empty())
    {
        for d in &c.derives {
            origins.insert(d.expr.span(), format!("{}.{}", c.name, d.name));
        }
        for a in &c.actions {
            block(&a.body, c, &mut uses);
        }
    }
    (origins, uses)
}

/// A later read can name a written slot or reach it through a derive.
/// Count shadowed names, the current target and sibling arms conservatively.
fn later_read<'a>(
    stmts: &'a [Stmt],
    written: &mut BTreeSet<&'a str>,
    derives: &BTreeMap<&str, &contract_syntax::Binding>,
) -> bool {
    stmts.iter().any(|s| {
        let prior = !written.is_empty();
        if let Stmt::Assign { target, .. } = s {
            written.insert(target);
        }
        let relevant = |e: &Expr| match e {
            Expr::Ident(n, _) => written.contains(n.as_str()) || derives.contains_key(n.as_str()),
            _ => false,
        };
        let reads = |e: &Expr| prior && e.walk().any(relevant);
        match s {
            Stmt::Assign { expr, .. } | Stmt::Let { expr, .. } => reads(expr),
            Stmt::Command { args, .. } | Stmt::Send { args, .. } => {
                args.iter().chain(s.send_key()).any(reads)
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                reads(cond)
                    || later_read(then, written, derives)
                    || later_read(otherwise, written, derives)
            }
            Stmt::Match { some, none, .. } => {
                prior || later_read(&some.1, written, derives) || later_read(none, written, derives)
            }
            Stmt::MatchArms { arms, .. } => {
                prior
                    || arms
                        .iter()
                        .any(|arm| later_read(&arm.body, written, derives))
            }
            Stmt::Call { body, .. } => later_read(body, written, derives),
            Stmt::Refresh { .. } | Stmt::More { .. } | Stmt::Retry { .. } => false,
        }
    })
}

/// Conservative slot closures only prune impossible reads. The precise walk
/// still owns scope, guards, fields and the diagnostic's dependency path.
fn dependencies<'a>(
    derives: &BTreeMap<&'a str, &'a contract_syntax::Binding>,
    slots: &BTreeSet<&'a str>,
) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
    fn expr<'a>(
        e: &'a Expr,
        derives: &BTreeMap<&'a str, &'a contract_syntax::Binding>,
        slots: &BTreeSet<&'a str>,
        memo: &mut BTreeMap<&'a str, BTreeSet<&'a str>>,
        out: &mut BTreeSet<&'a str>,
    ) {
        if let Expr::Ident(n, _) = e {
            if let Some(d) = derives.get(n.as_str()) {
                if !memo.contains_key(n.as_str()) {
                    // Cycles are already refused by the type pass.
                    memo.insert(&d.name, BTreeSet::new());
                    let mut closure = BTreeSet::new();
                    expr(&d.expr, derives, slots, memo, &mut closure);
                    memo.insert(&d.name, closure);
                }
                out.extend(&memo[n.as_str()]);
            } else if slots.contains(n.as_str()) {
                out.insert(n);
            }
        }
        for (inner, _) in e.scoped_operands() {
            expr(inner, derives, slots, memo, out);
        }
    }
    let mut memo = BTreeMap::new();
    for d in derives.values() {
        if !memo.contains_key(d.name.as_str()) {
            let mut closure = BTreeSet::new();
            expr(&d.expr, derives, slots, &mut memo, &mut closure);
            memo.insert(d.name.as_str(), closure);
        }
    }
    memo
}

pub(super) fn check(file: &File, expanded: &Expanded) -> Vec<AnalyzeError> {
    check_with(
        file,
        expanded,
        #[cfg(test)]
        Fault::None,
    )
}

fn check_with(file: &File, expanded: &Expanded, #[cfg(test)] fault: Fault) -> Vec<AnalyzeError> {
    let (mut out, mut paths) = (Vec::new(), Paths::new());
    check_component_rereads(
        file,
        &expanded.root,
        (&mut out, &mut paths),
        #[cfg(test)]
        fault,
    );
    for e in &mut out {
        let others = paths[&(e.span, e.related[0].span)].len() - 1;
        if others > 0 {
            let s = if others == 1 { "" } else { "s" };
            e.message += &format!(
                " The same assignment reaches this read on {others} other path{s} through actions."
            );
        }
    }
    out
}

fn check_component_rereads(
    file: &File,
    c: &Component,
    (out, paths): (&mut Vec<AnalyzeError>, &mut Paths),
    #[cfg(test)] fault: Fault,
) {
    let derives = c.derives.iter().map(|d| (d.name.as_str(), d)).collect();
    let candidates: Vec<_> = c
        .actions
        .iter()
        .filter(|a| later_read(&a.body, &mut BTreeSet::new(), &derives))
        .collect();
    if candidates.is_empty() {
        return;
    }
    let slots: BTreeSet<&str> = c
        .states
        .iter()
        .map(|s| s.name.as_str())
        .chain(c.mutations.iter().map(|m| m.name.as_str()))
        .collect();
    let dependencies = dependencies(&derives, &slots);
    let (origins, uses) = provenance(file);
    for a in candidates {
        let mut walk = Walk {
            derives: &derives,
            dependencies: &dependencies,
            slots: &slots,
            action: &a.name,
            calls: Vec::new(),
            blocks: Vec::new(),
            binders: Vec::new(),
            statement: a.span,
            updating: None,
            assigning: None,
            origins: &origins,
            uses: &uses,
            out,
            paths,
            derived: Vec::new(),
            #[cfg(test)]
            fault,
        };
        walk.block(
            &a.body,
            &mut Guard::new(),
            &mut Written::new(),
            &mut a.params.iter().map(|p| p.name.as_str()).collect(),
        );
    }
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    DeriveChain,
    BeforeWrite,
    Exclusive,
    CalledWrite,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_guard_cleared_in_the_else_arm_exposes_an_earlier_write() {
        let file = contract_syntax::parse(
            r#"component App:
  state k = 1
  state n = 0
  state m = 0
  action go(flag: bool):
    if k == 1:
      n = 1
    if flag:
      m = 0
    else:
      k = 2
    if k == 2:
      m = n
  view:
    text m"#,
        )
        .unwrap();
        let expanded = contract_syntax::expand(&file).unwrap();
        let errors = check(&file, &expanded);
        let reads: Vec<_> = errors
            .iter()
            .map(|e| (e.span.line, e.related[0].span.line))
            .collect();
        assert_eq!(reads, [(12, 11), (13, 7)]);
    }

    #[test]
    fn fixtures_refuse_each_seeded_analysis_fault() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../cli/tests/fixtures/read-after-write");
        for (fault, fixture, stale) in [
            (Fault::DeriveChain, "derive-chain.refuse.contract", true),
            (Fault::BeforeWrite, "direct.accept.contract", false),
            (Fault::Exclusive, "conditional-write.accept.contract", false),
            (Fault::CalledWrite, "callee-write.refuse.contract", true),
        ] {
            let src = std::fs::read_to_string(root.join(fixture)).unwrap();
            let file = contract_syntax::parse(&src).unwrap();
            if fault == Fault::Exclusive {
                // Repeating the first arm still reads only k. The next arm reads n.
                let body = &file.components[0].actions[0].body;
                let mut written = BTreeSet::from(["n"]);
                let derives = BTreeMap::new();
                assert!(!later_read(&body[..1], &mut written, &derives));
                assert!(later_read(&body[1..], &mut written, &derives));
            }
            let expanded = contract_syntax::expand(&file).unwrap();
            let refuses = |fault| !check_with(&file, &expanded, fault).is_empty();
            assert_eq!(refuses(Fault::None), stale, "{fixture}");
            assert_ne!(refuses(fault), stale, "seed survived: {fixture}");
        }
    }
}
