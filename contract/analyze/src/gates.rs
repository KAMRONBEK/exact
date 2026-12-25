//! @ref LLP 1092 D9 — a gated task's gate and key are read at commits, not
//! as the clock moves: one that reads `performanceNow()`, directly, through a derive
//! or through a `fn` body, is refused (`analyze-task-gate-clock`).

use super::AnalyzeError;
use contract_syntax::inline::routes::collect_expr_idents;
use contract_syntax::{
    BinOp, Component, Expanded, Expr, FnDecl, MutationMode, Stmt, Task, TaskKind, UnOp,
};
use std::collections::{BTreeMap, BTreeSet};

/// Task and sequence expressions that cannot observe a moving clock.
pub(super) fn check(expanded: &Expanded, fns: &[FnDecl]) -> Vec<AnalyzeError> {
    let c = &expanded.root;
    let mut errors = reactive_cycles(c, &expanded.framed_tasks, fns);
    for t in c.tasks.iter().chain(&expanded.framed_tasks) {
        let delay = (t.kind == TaskKind::After && (t.gate.is_some() || t.key.is_some()))
            .then_some(&t.timer.0);
        for (what, e) in [
            ("gate", t.gate.as_ref()),
            ("key", t.key.as_ref()),
            ("delay", delay),
        ] {
            let Some(e) = e else { continue };
            let Some(through) = clock_path(e, c, fns) else {
                continue;
            };
            let name = &t.name;
            let (id, message) = if what == "delay" {
                ("analyze-task-delay-clock", format!(
                    "`task {name}`'s computed `after` delay reads `performanceNow()`{through}. Use a duration from state such as `after(backoffMs, …)`. The timer measures from the commit that arms it."
                ))
            } else {
                ("analyze-task-gate-clock", format!(
                    "`task {name}`'s {what} reads `performanceNow()`{through}. A gate is read at commits, not as the clock moves, so an `after` gated on `performanceNow()` cannot be dropped before it fires, and an `every` stops up to an interval late. Gate on state (`toast != \"\"`) and let `after(5000, …)` measure the time"
                ))
            };
            errors.push(AnalyzeError {
                id,
                message,
                span: e.span(),
                related: Vec::new(),
            });
        }
    }
    // @ref LLP 1125 D2 — a sequence's gate and key as a task's; its `play`
    // arguments are re-read after every commit, not as the clock moves, so
    // one that reads the clock would change at commits only.
    for q in &c.sequences {
        let options = q
            .options
            .iter()
            .map(|(name, e, _)| (name.as_str(), Some(e)));
        let gates = [("gate", q.gate.as_ref()), ("key", q.key.as_ref())];
        let play = [("tracks", Some(&q.tracks))].into_iter().chain(options);
        for (what, e) in gates.into_iter().chain(play) {
            let Some(e) = e else { continue };
            let Some(through) = clock_path(e, c, fns) else {
                continue;
            };
            let gate = matches!(what, "gate" | "key");
            errors.push(AnalyzeError {
                id: if gate { "analyze-task-gate-clock" } else { "analyze-sequence-clock" },
                message: if gate {
                    format!("`sequence {}`'s {what} reads `performanceNow()`{through}. A gate is read at commits, not as the clock moves; gate on state (`playing`)", q.name)
                } else {
                    format!("`sequence {}`'s `{what}` reads `performanceNow()`{through}. `play`'s arguments are re-read at commits, not as the clock moves; the runner times each step from the beat, so say where in the pattern a step falls (`beat=`), not when", q.name)
                },
                span: e.span(),
                related: Vec::new(),
            });
        }
    }
    errors
}

fn clock_path(e: &Expr, c: &Component, fns: &[FnDecl]) -> Option<String> {
    Some(
        match clock(e, c, fns, &mut BTreeSet::new(), &BTreeSet::new())? {
            Through::Direct => String::new(),
            Through::Derive(d) => format!(" through `{d}`"),
            Through::Fn(f) => format!(" through `fn {f}`"),
        },
    )
}

enum Through {
    Direct,
    Derive(String),
    Fn(String),
}

/// Where `e` reads the clock, if it does: `performanceNow()` itself, or the first
/// derive or `fn` whose value does.
fn clock<'a>(
    e: &'a Expr,
    c: &'a Component,
    fns: &'a [FnDecl],
    seen: &mut BTreeSet<(&'static str, &'a str)>,
    bound: &BTreeSet<&'a str>,
) -> Option<Through> {
    match e {
        Expr::Call(name, args, _)
            if name == "performanceNow"
                && args.is_empty()
                && !fns.iter().any(|f| f.name == "performanceNow") =>
        {
            Some(Through::Direct)
        }
        Expr::Call(name, args, _) => {
            if let Some(f) = fns.iter().find(|f| &f.name == name) {
                if seen.insert(("fn", &f.name)) {
                    let locals = f.params.iter().map(|p| p.name.as_str()).collect();
                    if clock(&f.body, c, fns, seen, &locals).is_some() {
                        return Some(Through::Fn(shown(name)));
                    }
                }
            }
            args.iter().find_map(|a| clock(a, c, fns, seen, bound))
        }
        Expr::Ident(name, _) if !bound.contains(name.as_str()) => {
            if seen.insert(("derive", name)) {
                if let Some(d) = c.derives.iter().find(|d| d.name == *name) {
                    // A derive's inputs belong to its declaration, not the caller's locals.
                    return clock(&d.expr, c, fns, seen, &BTreeSet::new())
                        .map(|_| Through::Derive(shown(name)));
                }
            }
            None
        }
        _ => e.scoped_operands().find_map(|(x, binds)| {
            if binds.is_empty() {
                return clock(x, c, fns, seen, bound);
            }
            let mut locals = bound.clone();
            locals.extend(binds.iter());
            clock(x, c, fns, seen, &locals)
        }),
    }
}

/// A name as written: a lifted child's `name#N` without its suffix.
fn shown(name: &str) -> String {
    contract_syntax::inline::calls::shown(name).to_string()
}

/// Both change tasks and page requests depend on the free inputs of every
/// derive and resource they read. A write back into that set retriggers them.
fn reactive_cycles(c: &Component, framed: &[Task], fns: &[FnDecl]) -> Vec<AnalyzeError> {
    let tasks: Vec<_> = c
        .tasks
        .iter()
        .chain(framed)
        .filter(|t| t.kind == TaskKind::Change)
        .collect();
    // Setting one of these cancels its pending send, which asks for its resources again.
    let cancellable: Vec<_> = (c.mutations.iter())
        .filter(|m| m.mode == MutationMode::Newest && !m.refreshes.is_empty())
        .collect();
    if tasks.is_empty() && cancellable.is_empty() && !c.resources.iter().any(|r| r.pages.is_some())
    {
        return Vec::new();
    }
    let mut dependencies = BTreeMap::new();
    for d in &c.derives {
        let mut free = BTreeSet::new();
        collect_expr_idents(&d.expr, &mut BTreeSet::new(), &mut free);
        dependencies.insert(d.name.as_str(), free);
    }
    for r in &c.resources {
        dependencies.insert(r.name.as_str(), r.request_reads());
    }
    let inputs = |roots: &BTreeSet<String>| {
        let mut pending: Vec<_> = roots.iter().cloned().collect();
        let mut read = BTreeSet::new();
        while let Some(name) = pending.pop() {
            if read.contains(&name) {
                continue;
            }
            if let Some(more) = dependencies.get(name.as_str()) {
                pending.extend(more.iter().cloned());
            }
            read.insert(name);
        }
        read
    };
    let mut errors = Vec::new();
    for r in &c.resources {
        let Some(pages) = &r.pages else { continue };
        if inputs(&dependencies[r.name.as_str()]).contains(&r.name) {
            errors.push(AnalyzeError {
                id: "analyze-resource-pages-cycle",
                message: format!("`{}` reads its own result or status. Base the request and gate on independent inputs and use the reply parameter in `next`.", shown(&r.name)),
                span: pages.span,
                related: Vec::new(),
            });
        }
        let mut seen = BTreeSet::new();
        let request = BTreeSet::from([pages.cursor.as_str()]);
        let mut next = BTreeSet::from([pages.page.as_str()]);
        next.extend(pages.prev.as_deref());
        if r.args
            .iter()
            .any(|e| clock(e, c, fns, &mut seen, &request).is_some())
            || r.gate
                .as_ref()
                .is_some_and(|e| clock(e, c, fns, &mut seen, &BTreeSet::new()).is_some())
            || clock(&pages.next, c, fns, &mut seen, &next).is_some()
        {
            errors.push(AnalyzeError {
                id: "analyze-resource-pages-clock",
                message: format!("the query for `{}` reads `performanceNow()`. Sample the clock into state in an action so the query stays stable between pages.", shown(&r.name)),
                span: pages.span,
                related: Vec::new(),
            });
        }
    }
    let trigger = |t: &Task| {
        let mut free = BTreeSet::new();
        for e in t.gate.iter().chain(t.key.iter()) {
            collect_expr_idents(e, &mut BTreeSet::new(), &mut free);
        }
        inputs(&free)
    };
    let reads: Vec<_> = tasks.iter().map(|t| trigger(t)).collect();
    // `sends` holds the mutations a body sends. Only a send runs a mutation's refreshes and
    // `then`. What an assignment can refresh, by a cancellation, is checked below.
    fn effects<'a>(body: &'a [Stmt], out: &mut BTreeSet<&'a str>, sends: &mut BTreeSet<&'a str>) {
        for s in statements(body) {
            match s {
                Stmt::Send { target, .. } => {
                    out.insert(target);
                    sends.insert(target);
                }
                Stmt::Assign { target, .. }
                | Stmt::Refresh { target, .. }
                | Stmt::More { target, .. }
                | Stmt::Retry { target, .. } => {
                    out.insert(target);
                }
                _ => {}
            }
        }
    }
    let written = |t: &Task| {
        let mut out = BTreeSet::new();
        let mut sends = BTreeSet::new();
        if let Some(a) = c.actions.iter().find(|a| a.name == t.timer.1) {
            effects(&a.body, &mut out, &mut sends);
        }
        let mut seen = BTreeSet::new();
        loop {
            let before = seen.len();
            for m in &c.mutations {
                if !sends.contains(m.name.as_str()) || !seen.insert(m.name.as_str()) {
                    continue;
                }
                out.extend(m.refreshes.iter().map(|(n, _)| n.as_str()));
                for (name, _) in m.continuations() {
                    if let Some(a) = c.actions.iter().find(|a| &a.name == name) {
                        effects(&a.body, &mut out, &mut sends);
                    }
                }
            }
            if seen.len() == before {
                break;
            }
        }
        out
    };
    let writes: Vec<_> = tasks.iter().map(|t| written(t)).collect();
    let edges: Vec<Vec<usize>> = writes
        .iter()
        .map(|written| {
            reads
                .iter()
                .enumerate()
                .filter_map(|(i, read)| {
                    written.iter().any(|name| read.contains(*name)).then_some(i)
                })
                .collect()
        })
        .collect();
    for (start, task) in tasks.iter().enumerate() {
        let mut pending = edges[start].clone();
        let mut visited = BTreeSet::new();
        while let Some(i) = pending.pop() {
            if i == start {
                errors.push(AnalyzeError { id: "analyze-change-cycle",
                    message: format!("`task {}` can change its own gate or key through its action or another change task. Use a derive for pure values; a change action must not write or refresh an input of its trigger", task.name),
                    span: task.span, related: Vec::new() });
                break;
            }
            if visited.insert(i) {
                pending.extend(&edges[i]);
            }
        }
    }
    if cancellable.is_empty() {
        return errors;
    }
    let sent: BTreeSet<_> = (c.actions.iter())
        .flat_map(|a| statements(&a.body))
        .filter_map(|s| match s {
            Stmt::Send { target, .. } => Some(target.as_str()),
            _ => None,
        })
        .collect();
    // A task that waits for a resource and cancels a send that refreshes it would run once
    // more when the resource answers. A task that asks for the resource itself is a poll, and
    // one that writes another input of its trigger decides by that whether it runs again.
    for t in c.tasks.iter().chain(framed) {
        let once = matches!(t.kind, TaskKind::Change | TaskKind::After);
        let action = c.actions.iter().find(|a| a.name == t.timer.1);
        let Some(action) = action.filter(|_| once) else {
            continue;
        };
        let (body, read) = (statements(&action.body), trigger(t));
        let mutation = |n: &str| c.mutations.iter().find(|m| m.name == n);
        let decides = body.iter().any(|s| match s {
            Stmt::Assign { target, .. }
            | Stmt::Refresh { target, .. }
            | Stmt::Retry { target, .. } => read.contains(target) && mutation(target).is_none(),
            Stmt::Send { target, .. } => {
                mutation(target).is_some_and(|m| m.refreshes.iter().any(|(n, _)| read.contains(n)))
            }
            _ => false,
        });
        if decides {
            continue;
        }
        let waits = statuses(t, &read, c);
        let found = cancellable.iter().find_map(|m| {
            let name = m.name.as_str();
            let set = |s: &&Stmt| matches!(s, Stmt::Assign { target, .. } if target == name);
            let shut = |gate| settled(gate, true, name, c, &mut BTreeMap::new());
            let cancels =
                sent.contains(name) && body.iter().any(set) && !t.gate.as_ref().is_some_and(shut);
            let resource = m.refreshes.iter().find(|(n, _)| waits.contains(n.as_str()));
            resource
                .filter(|_| cancels)
                .map(|(n, _)| (shown(name), shown(n)))
        });
        if let Some((mutation, resource)) = found {
            errors.push(AnalyzeError {
                id: "analyze-change-cycle",
                message: format!("`task {}` can start itself again: setting `{mutation}` can ask for `{resource}` again, and its gate or key reads the status of `{resource}`. Read the value of `{resource}` there instead", t.name),
                span: t.span,
                related: Vec::new(),
            });
        }
    }
    errors
}

/// The names whose request status, not value, a task's trigger reads, also through the derives
/// and requests in `read`.
fn statuses<'a>(t: &'a Task, read: &BTreeSet<String>, c: &'a Component) -> BTreeSet<&'a str> {
    let status = |name: &str| {
        matches!(name, "pending" | "failed" | "failure" | "current")
            || contract_types::page_status(name).is_some()
    };
    let derived = c.derives.iter().filter(|d| read.contains(&d.name));
    let asked = c.resources.iter().filter(|r| read.contains(&r.name));
    let requests = asked.flat_map(|r| {
        let rows = r
            .each
            .iter()
            .flat_map(|e| [&e.list].into_iter().chain(&e.key));
        let pages = r.pages.iter().map(|p| &p.next);
        r.args.iter().chain(&r.gate).chain(rows).chain(pages)
    });
    (t.gate.iter().chain(&t.key))
        .chain(derived.map(|d| &d.expr))
        .chain(requests)
        .flat_map(Expr::walk)
        .filter_map(|e| match e {
            Expr::Call(name, args, _) if status(name) => match args.first() {
                Some(Expr::Ident(name, _)) => Some(name.as_str()),
                _ => None,
            },
            // The arms of a match on a resource name its states.
            Expr::EnumMatch { outcome, .. } => outcome.as_ref().map(|o| o.name.as_str()),
            _ => None,
        })
        .collect()
}

/// Whether `gate` can be `open` only while `mutation` has no pending send. `known` holds the
/// answers for derives, and `false` for one that is being read, as a derive can name itself.
fn settled<'a>(
    gate: &'a Expr,
    open: bool,
    mutation: &str,
    c: &'a Component,
    known: &mut BTreeMap<(&'a str, bool), bool>,
) -> bool {
    match gate {
        Expr::Binary(op @ (BinOp::And | BinOp::Or), a, b, _) => {
            let a = settled(a, open, mutation, c, known);
            let b = settled(b, open, mutation, c, known);
            if (*op == BinOp::And) == open {
                a || b
            } else {
                a && b
            }
        }
        Expr::Unary(UnOp::Not, e, _) => settled(e, !open, mutation, c, known),
        // A new send clears the failure of the last one.
        Expr::Call(name, args, _) if name == if open { "failed" } else { "pending" } => {
            matches!(args.as_slice(), [Expr::Ident(of, _)] if of == mutation)
        }
        Expr::Ident(name, _) => {
            let key = (name.as_str(), open);
            if let Some(answer) = known.get(&key) {
                return *answer;
            }
            known.insert(key, false);
            let derive = c.derives.iter().find(|d| &d.name == name);
            let answer = derive.is_some_and(|d| settled(&d.expr, open, mutation, c, known));
            known.insert(key, answer);
            answer
        }
        _ => false,
    }
}

/// The statements of a body and of every block and call in it, without the blocks themselves.
fn statements(body: &[Stmt]) -> Vec<&Stmt> {
    let mut out = Vec::new();
    for s in body {
        match s {
            Stmt::If {
                then, otherwise, ..
            } => out.extend(statements(then).into_iter().chain(statements(otherwise))),
            Stmt::Match { some, none, .. } => {
                out.extend(statements(&some.1).into_iter().chain(statements(none)));
            }
            Stmt::MatchArms { arms, .. } => {
                out.extend(arms.iter().flat_map(|arm| statements(&arm.body)));
            }
            Stmt::Call { body, .. } => out.extend(statements(body)),
            _ => out.push(s),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A task that waits for a list must not set the mutation whose cancellation reads the
    /// list again: it would run once more when the list answers.
    #[test]
    fn a_task_does_not_wait_for_a_list_that_only_its_cancellation_refreshes() {
        let check = |timer: &str, trigger: &str, mutation: &str, sent: &str, more: &str| {
            let src = format!(
                "source track() -> number:
  method \"POST\"
  url \"https://example.test/track\"
component App:
  state step = 1
  state reported = false
  state picked: option<string> = none
  resource feed = watch() as shape number
  resource other = watch() as shape number
  resource details = detail(id) for id in (pending(feed) ? [] : [step]) as shape string
  resource tail = fetch(cursor)
    pages cursor: number
    next (page, prev) => some(page)
    limit 4
    as shape number
  mutation saved as shape number {mutation}
  mutation log as shape number
    then report2
  derive saving = pending(saved)
  derive idle = idle && !pending(feed)
  derive loading = pending(feed)
  derive ready = match feed {{ case Pending => false, case _ => true }}
  derive open = match picked {{ case some(feed) => match feed {{ case \"a\" => true, case _ => false }}, case none => false }}
  task tidy {trigger}:
    {timer}
  action report:
    saved = none
    send log = track()
    {more}
  action report2:
    reported = true
  action save:
    send {sent} = track()
  view:
    button \"Save\" press=save
"
            );
            let file = contract_syntax::parse(&src).unwrap();
            let checked = contract_types::check(&file, |_| false).unwrap();
            check(&checked.expanded, &file.fns)
        };
        let waiting = "when !pending(feed) key=feed";
        for (trigger, mutation, sent, refused) in [
            (waiting, "refreshes feed", "saved", true),
            ("when !loading key=feed", "refreshes feed", "saved", true),
            ("when ready key=feed", "refreshes feed", "saved", true),
            (
                "when details.length > 0 key=step",
                "refreshes feed",
                "saved",
                true,
            ),
            ("key=failed(feed)", "refreshes feed", "saved", true),
            ("key=failedMore(tail)", "refreshes tail", "saved", true),
            ("key=feed", "refreshes feed", "saved", false),
            ("when feed > 0 key=feed", "refreshes feed", "saved", false),
            ("when open key=feed", "refreshes feed", "saved", false),
            (waiting, "queue refreshes feed", "saved", false),
            (waiting, "refreshes other", "saved", false),
            (waiting, "refreshes feed", "log", false),
        ] {
            for timer in ["change(report)", "after(300, report)"] {
                let errors = check(timer, trigger, mutation, sent, "let _ = 0");
                let refused = usize::from(refused);
                assert_eq!(
                    errors.len(),
                    refused,
                    "{timer}, {trigger}, {mutation}, {sent}"
                );
                for e in errors {
                    assert_eq!(e.id, "analyze-change-cycle");
                    let list = mutation.trim_start_matches("refreshes ");
                    for part in [
                        format!("setting `saved` can ask for `{list}` again"),
                        format!("Read the value of `{list}`"),
                    ] {
                        assert!(e.message.contains(&part), "{}", e.message);
                    }
                }
            }
        }
        let after = |gate: &str, more: &str| {
            let trigger = format!("when !pending(feed) && {gate} key=step");
            check(
                "after(300, report)",
                &trigger,
                "refreshes feed",
                "saved",
                more,
            )
            .len()
        };
        let nothing = "let _ = 0";
        assert_eq!(after("!failed(saved)", nothing), 1);
        assert_eq!(after("!failed(log)", nothing), 1);
        assert_eq!(after("idle", nothing), 1);
        // The list can answer before `log`, whose answer sets `reported`.
        assert_eq!(after("!reported", nothing), 1);
        // Another page is no new request for the list.
        assert_eq!(after("!pending(tail)", "more tail"), 1);
        // No save is pending when these gates open.
        assert_eq!(after("!pending(saved)", nothing), 0);
        assert_eq!(after("failed(saved)", nothing), 0);
        assert_eq!(after("!saving", nothing), 0);
        assert_eq!(after("!(saving || step == 1)", nothing), 0);
        assert_eq!(after("(!saving && step == 1 || !saving)", nothing), 0);
        // The action keeps the gate shut, or refreshes the list itself, as a poll does.
        assert_eq!(after("step == 1", "step = 2"), 0);
        assert_eq!(after("step == 1", "refresh feed"), 0);
    }

    fn check_feed(next: &str, extra: &str) -> Vec<AnalyzeError> {
        let src = format!(
            "component App:
  state step = 1
  resource feed = fetch(cursor)
    pages cursor: number
    next (page, prev) => {next}
    limit 4
    as shape number
  {extra}
  view:
    text \"ok\"
"
        );
        let file = contract_syntax::parse(&src).unwrap();
        let checked = contract_types::check(&file, |_| false).unwrap();
        check(&checked.expanded, &file.fns)
    }

    #[test]
    fn page_requests_cannot_change_their_own_identity() {
        let capture = "some(page + step)";
        let action = "action advance\n    more feed";
        assert!(check_feed(capture, action).is_empty());
        for (next, extra, id) in [
            ("some(feed.length)", action, "analyze-resource-pages-cycle"),
            ("some(size)", "derive size = feed.length", "analyze-resource-pages-cycle"),
            ("some(tick)", "derive tick = performanceNow()", "analyze-resource-pages-clock"),
            (capture, "task load key=hasMore(feed):\n    change(increase)\n  action increase\n    step = step + 1", "analyze-change-cycle"),
        ] {
            let errors = check_feed(next, extra);
            assert_eq!(errors.iter().map(|e| e.id).collect::<Vec<_>>(), [id], "{next}");
        }
    }
}
