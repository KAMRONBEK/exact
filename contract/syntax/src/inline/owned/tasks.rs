//! Tasks of a component, which run at the root while their arm is shown.
use super::*;

/// Both the root timer and the checks on a framed task read its inputs outside the view.
pub(in crate::inline) fn task_inputs(
    task: &crate::ast::Task,
    child: &mut Subst<'_, Expr>,
    lets: &[(String, Expr)],
) -> (Option<Expr>, Option<Expr>, Expr) {
    let mut bind = |e: &Expr| with_lets(subst_expr(e, child), lets);
    (
        task.gate.as_ref().map(&mut bind),
        task.key.as_ref().map(&mut bind),
        bind(&task.timer.0),
    )
}

pub(in crate::inline) fn lift_tasks(
    c: &Component,
    n: u32,
    child: &mut Subst<'_, Expr>,
    span: crate::Span,
    routed: bool,
    ctx: &mut Ctx<'_>,
) -> Option<Vec<Action>> {
    let shown = placement(ctx, span).filter(|_| !routed);
    let Some(shown) = shown else {
        let name = c.declared_name();
        let timer = c
            .tasks
            .iter()
            .find(|t| !t.options.is_empty())
            .unwrap_or(&c.tasks[0]);
        let task = &timer.name;
        let page = ctx.route_entry.is_some();
        let mut frame = String::new();
        if framed_row(ctx) && c.frame_blocker().is_none() {
            let steps = c.frame_task_steps();
            frame = format!(" If this call can keep a component frame, {steps}.");
        }
        let rule = match page {
            true => format!("`{name}` owns task `{task}`, which cannot run on this route screen. Move the task and the state that it uses to the root component, `provide` them there and take them in `{name}` with `inject` (`contract vocab task`)."),
            false => format!("`{name}` owns task `{task}`. A root timer cannot reach state in a `for` row, an optional `match` arm, a repeated or conditional tab panel or a route screen. Declare the task and the state that it uses in the root, and pass them to `{name}` as props. A route screen takes them with `inject` (`contract vocab task`)."),
        };
        let message = ctx.file.misplaced(c, task, rule + &frame, "");
        ctx.refuse("syntax-child-request-place", message, span);
        return None;
    };
    let mut wrappers = Vec::new();
    for t in &c.tasks {
        let (_, action, at) = &t.timer;
        let (own, key, delay) = task_inputs(t, child, &ctx.lets);
        let gate = gated(&shown, own, t.span);
        // The action's substitution is a call with its captured props.
        let call = child.map().get(action);
        let call = call.map(|call| with_lets(call.clone(), &ctx.lets));
        let exprs = gate.iter().chain(&key).chain([&delay]).chain(&call);
        if let Some(read) = framed_read(ctx, exprs) {
            let name = c.declared_name();
            ctx.refuse(
                "syntax-child-request-state",
                format!(
                    "Task `{}` in `{name}` reads `{read}`, which belongs to an enclosing arm. Pass a value from outside the arm so the root timer can read it.",
                    t.name
                ),
                t.span,
            );
            continue;
        }
        let wrapper = || lifted(&format!("@task:{}", t.name), n);
        let action = callback(
            action,
            *at,
            child.map(),
            &ctx.lets,
            wrapper,
            &[],
            &mut wrappers,
        );
        ctx.extra_tasks.push(crate::ast::Task {
            name: lifted(&t.name, n),
            kind: t.kind,
            gate,
            key,
            timer: (delay, action, *at),
            // Scheduling options are literals. A prop named `idle` cannot bind `wait=idle`.
            options: t.options.clone(),
            span: t.span,
        });
    }
    Some(wrappers)
}

/// The first name in `exprs` that an arm instance owns or a `match` arm
/// binds, which a root timer cannot read, as its author wrote it.
fn framed_read<'e>(ctx: &Ctx<'_>, exprs: impl IntoIterator<Item = &'e Expr>) -> Option<String> {
    if ctx.gates.is_empty() {
        return None;
    }
    let mut reads = BTreeSet::new();
    for e in exprs {
        super::routes::collect_expr_idents(e, &mut BTreeSet::new(), &mut reads);
    }
    let framed = |id: &&String| {
        ctx.binders.contains(*id)
            || arm_mutations(&ctx.extra_mutations, &ctx.requests).any(|name| name == *id)
            || (ctx.extra_states.iter())
                .any(|(b, owner, _)| matches!(owner, Owner::Arm { .. }) && &b.name == *id)
    };
    let id = reads.iter().find(framed)?;
    Some(id.split('#').next().unwrap_or(id).to_string())
}

/// Refuse a task-owning use's state that starts from what its arm owns or
/// binds: the state lives in a root slot, which the root initializes.
pub(in crate::inline) fn refuse_framed_state(
    c: &Component,
    expr: &Expr,
    st: &Binding,
    ctx: &mut Ctx<'_>,
) {
    if let Some(read) = framed_read(ctx, [expr]) {
        let name = c.declared_name();
        ctx.refuse(
            "syntax-child-request-state",
            format!(
                "State `{}` in `{name}` starts from `{read}`, which belongs to an enclosing arm. This child initializes its state at launch. Pass the initial value from outside the arm.",
                st.name
            ),
            st.span,
        );
    }
}

/// A callback passed as an action prop can reach its parent's state
/// without capturing a value. Its body is available only after call expansion.
pub(in crate::inline) fn check_task_actions(
    root: &Component,
    owners: &[Owner],
    requests: &BTreeMap<String, (Owner, u32)>,
    refused: &mut super::Refused,
) {
    if root.tasks.is_empty() {
        return;
    }
    let states: BTreeSet<_> = root
        .states
        .iter()
        .zip(owners)
        .filter(|(_, owner)| matches!(owner, Owner::Arm { .. }))
        .map(|(s, _)| s.name.as_str())
        .collect();
    let mutations: BTreeSet<_> = arm_mutations(&root.mutations, requests)
        .map(String::as_str)
        .collect();
    if states.is_empty() && mutations.is_empty() {
        return;
    }
    let actions: HashMap<_, _> = root.actions.iter().map(|a| (&a.name, a)).collect();
    for task in &root.tasks {
        let Some(action) = actions.get(&task.timer.1) else {
            continue;
        };
        let mut names = BTreeSet::new();
        derives::stmt_reads(&action.body, &mut names);
        names.extend(action.effects().iter().map(|effect| effect.target));
        // Declaring the task beside a mutation does not make it reachable, so name a mutation first.
        let mutation = names.intersection(&mutations).next();
        let Some(used) = mutation.or_else(|| names.intersection(&states).next()) else {
            continue;
        };
        let used = used.split('#').next().unwrap();
        let task_name = task.name.split('#').next().unwrap();
        let remedy = if mutation.is_some() {
            format!("Move `{used}` and the action outside the arm so the timer can reach them.")
        } else {
            format!(
                "Declare the task in the component that owns `{used}`, which then keeps its value while the arm is hidden. To start over each time the arm shows, also add `key=` to the call of that component."
            )
        };
        let error = SyntaxError {
            id: "syntax-child-request-state",
            message: format!(
                "The action for task `{task_name}` uses `{used}` from an enclosing arm. {remedy}"
            ),
            span: task.span,
        };
        refused.push((task.name.clone(), error));
    }
}
