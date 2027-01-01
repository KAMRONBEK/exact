//! Lexically hygienic `Outcome` rewriting and gated-resource `when` hoisting (`LLP 1223.001` D6).

use crate::ast::vnext::{OutcomeSubject, OutcomeVariant};
use crate::ast::{
    BinOp, Binding, Component, Expr, File, MutationDecl, Node, PropertyForm, PropertyKind,
    ResourceDecl, ShapeDecl, Stmt, TemplatePart, TypeExpr, UnOp,
};
use crate::scope::STATUS_CALLS;
use crate::Span;
use std::collections::{BTreeMap, BTreeSet};

/// A resource's name by the name of the request that its status means.
type Requests = BTreeMap<String, String>;

struct OutcomeCtx<'a> {
    /// The first request of each resource with a second source (`fallback`).
    requests: Requests,
    component: String,
    inputs: BTreeSet<String>,
    statuses: BTreeMap<String, crate::Param>,
    res_gates: BTreeMap<String, Option<Expr>>,
    /// Resources whose declared record shape defines a field named `"ok"` or `"err"`.
    /// Field access (`r.ok`, `r.err`) on those resources reads the record field rather than
    /// hijacking it for an `Outcome` projection (`r is Ok` / `match r` / `failure(r)` remain).
    res_shape_fields: BTreeMap<String, (bool, bool)>,
    muts: BTreeSet<String>,
    operation_declared: bool,
    store_operations: &'a BTreeMap<Span, bool>,
    shadowed: BTreeSet<String>,
    used_gates: BTreeSet<String>,
}

/// Move the `when` of the resource `name` into a derive, unless it is in one.
pub(crate) fn hoist_gate(c: &mut Component, name: &str) {
    let gate = format!("__gate_{name}");
    let mut hoisted = None;
    for r in &mut c.resources {
        // A second source makes two requests of one resource.
        if r.name.split('@').next() != Some(name) {
            continue;
        }
        if let Some(expr) = r.gate.replace(Expr::Ident(gate.clone(), r.span)) {
            hoisted.get_or_insert((expr, r.span));
        }
    }
    if let Some((expr, span)) = hoisted.filter(|_| !c.derives.iter().any(|d| d.name == gate)) {
        c.derives.push(Binding {
            name: gate,
            expr,
            span,
        });
    }
}

/// What declares the name `operation`, whose call reads the state of a kept mutation.
pub(super) struct Operations {
    /// Whether the file does.
    declared: bool,
    /// For each call in a store, whether the store does. The component that owns the store has
    /// a copy of the call.
    stores: BTreeMap<Span, bool>,
}

impl Operations {
    pub(super) fn of(file: &File) -> Self {
        let declared = file.fns.iter().any(|f| f.name == "operation")
            || file.components.iter().any(|c| c.name == "operation")
            || file.shapes.iter().any(|s| s.name == "operation")
            || file.modules.iter().any(|m| m.name == "operation");
        let stores = file.components.iter().filter(|c| c.stores.declared);
        let calls = stores.flat_map(|store| {
            let hidden = declared || declares_operation(store);
            let exprs = crate::inline::store::exprs(store).into_iter();
            exprs.flat_map(Expr::walk).filter_map(move |e| match e {
                Expr::Call(name, _, span) if name == "operation" => Some((*span, hidden)),
                _ => None,
            })
        });
        Operations {
            declared,
            stores: calls.collect(),
        }
    }
}

fn declares_operation(c: &Component) -> bool {
    let params = c.props.iter().chain(&c.injects).map(|p| &p.name);
    let mut names = (params.chain(c.bindings().map(|b| &b.name)))
        .chain(c.resources.iter().map(|r| &r.name))
        .chain(c.mutations.iter().map(|m| &m.name))
        .chain(c.actions.iter().map(|a| &a.name));
    names.any(|name| name == "operation")
}

pub(super) fn reads_input_status(c: &Component) -> bool {
    if c.props.is_empty() && c.injects.is_empty() {
        return false;
    }
    let reads = |e: &Expr| {
        e.walk()
            .any(|e| matches!(e, Expr::Call(name, _, _) if STATUS_CALLS.contains(&name.as_str())))
    };
    fn in_body(body: &[Stmt], reads: fn(&Expr) -> bool) -> bool {
        body.iter()
            .any(|s| s.exprs().any(reads) || s.blocks().iter().any(|block| in_body(block, reads)))
    }
    Node::walk(&c.view).flat_map(Node::exprs).any(reads)
        || c.bindings().any(|b| reads(&b.expr))
        || c.actions
            .iter()
            .any(|a| in_body(&a.body, reads) || a.requires.iter().any(|r| reads(&r.expr)))
        || !c.requires.is_empty()
        || !c.properties.is_empty()
        || !c.tasks.is_empty()
        || !c.sequences.is_empty()
}

/// Hoist gated resource `when cond` into the declaring component's `derives` (`__gate_<r>`)
/// strictly on demand when `r` is observed via `Outcome` (`r.ok`, `r is Ok|Idle`, `match r`),
/// then rewrite unshadowed `.ok`, `.err`, `is Variant`, and attach `OutcomeSubject` metadata.
/// Pay-for-what-you-use (`P9`): gated resources without `Outcome` readers emit 0 extra derives.
pub(super) fn rewrite_component_outcomes(
    c: &mut Component,
    shapes: &[ShapeDecl],
    requests: &Requests,
    operations: &Operations,
    (read, sent): (&[ResourceDecl], &[MutationDecl]),
) {
    // A store's resources and mutations are read here by the names of injects.
    let resources = || c.resources.iter().chain(read);
    let res_gates: BTreeMap<String, Option<Expr>> = resources()
        .map(|r| {
            let gate_ref = r
                .gate
                .as_ref()
                .map(|_| Expr::Ident(format!("__gate_{}", r.name), r.span));
            (r.name.clone(), gate_ref)
        })
        .collect();
    let res_shape_fields: BTreeMap<String, (bool, bool)> = resources()
        .filter(|r| r.pages.is_none())
        .filter_map(|r| {
            let TypeExpr::Named(shape_name, _) = &r.shape else {
                return None;
            };
            let shape = shapes.iter().find(|s| s.name == *shape_name)?;
            let has_ok = shape.fields.iter().any(|f| f.name == "ok");
            let has_err = shape.fields.iter().any(|f| f.name == "err");
            (has_ok || has_err).then(|| (r.name.clone(), (has_ok, has_err)))
        })
        .collect();
    let muts: BTreeSet<String> = (c.mutations.iter().chain(sent))
        .map(|m| m.name.clone())
        .collect();
    if res_gates.is_empty() && muts.is_empty() && !reads_input_status(c) {
        return;
    }
    let inputs = c
        .props
        .iter()
        .chain(&c.injects)
        .map(|p| p.name.clone())
        .collect();

    let mut ctx = OutcomeCtx {
        requests: requests.clone(),
        component: c.name.clone(),
        inputs,
        statuses: BTreeMap::new(),
        res_gates,
        res_shape_fields,
        muts,
        operation_declared: operations.declared || declares_operation(c),
        store_operations: &operations.stores,
        shadowed: BTreeSet::new(),
        used_gates: BTreeSet::new(),
    };
    for s in &mut c.states {
        rewrite_outcome_expr(&mut s.expr, &mut ctx);
    }
    for p in c.provides.iter_mut().chain(&mut c.exposes) {
        rewrite_outcome_expr(&mut p.expr, &mut ctx);
    }
    for d in &mut c.derives {
        rewrite_outcome_expr(&mut d.expr, &mut ctx);
    }
    for arg in c.stores.lines_mut().flat_map(|used| &mut used.args) {
        rewrite_outcome_expr(arg, &mut ctx);
    }
    for r in &mut c.resources {
        if let Some(pages) = &mut r.pages {
            ctx.shadowed.insert(pages.page.clone());
            ctx.shadowed.extend(pages.prev.iter().cloned());
            rewrite_outcome_expr(&mut pages.next, &mut ctx);
            ctx.shadowed.clear();
            ctx.shadowed.insert(pages.cursor.clone());
        }
        let second = r
            .placeholder
            .iter_mut()
            .filter(|_| requests.contains_key(&r.name))
            .flat_map(|p| &mut p.args);
        for a in r.args.iter_mut().chain(second) {
            rewrite_outcome_expr(a, &mut ctx);
        }
        ctx.shadowed.clear();
        if let Some(g) = &mut r.gate {
            rewrite_outcome_expr(g, &mut ctx);
        }
    }
    for (target, _) in c.mutations.iter_mut().flat_map(|m| &mut m.refreshes) {
        ctx.name_request(target);
    }
    for owner in c
        .mutations
        .iter_mut()
        .filter_map(|m| m.keep.as_mut()?.owner.as_mut())
    {
        rewrite_outcome_expr(owner, &mut ctx);
    }
    for a in &mut c.actions {
        let mut added = Vec::new();
        for p in &a.params {
            if ctx.shadowed.insert(p.name.clone()) {
                added.push(p.name.clone());
            }
        }
        for required in &mut a.requires {
            rewrite_outcome_expr(&mut required.expr, &mut ctx);
        }
        rewrite_outcome_stmts(&mut a.body, &mut ctx);
        for p in added {
            ctx.shadowed.remove(&p);
        }
    }
    for required in &mut c.requires {
        rewrite_outcome_expr(&mut required.expr, &mut ctx);
    }
    for property in &mut c.properties {
        if let PropertyKind::After(action) = &property.kind {
            let action = c.actions.iter().find(|a| a.name == *action);
            let params = action.into_iter().flat_map(|a| &a.params);
            ctx.shadowed.extend(params.map(|p| p.name.clone()));
        }
        for line in &mut property.lines {
            if let PropertyForm::Expr(e) = &mut line.form {
                rewrite_outcome_expr(e, &mut ctx);
            }
        }
        ctx.shadowed.clear();
    }
    for t in &mut c.tasks {
        rewrite_outcome_expr(&mut t.timer.0, &mut ctx);
        if let Some(g) = &mut t.gate {
            rewrite_outcome_expr(g, &mut ctx);
        }
        if let Some(k) = &mut t.key {
            rewrite_outcome_expr(k, &mut ctx);
        }
    }
    for q in &mut c.sequences {
        let options = q.options.iter_mut().map(|(_, value, _)| value);
        let play = std::iter::once(&mut q.tracks).chain(options);
        for e in q.gate.iter_mut().chain(&mut q.key).chain(play) {
            rewrite_outcome_expr(e, &mut ctx);
        }
    }
    rewrite_outcome_nodes(&mut c.view, &mut ctx);
    c.injects.extend(ctx.statuses.into_values());

    // Only hoist `when cond` into `derive __gate_<r>` for gated resources actually observed
    // by `Outcome` constructs (`P9`: zero extra bytes or unconditional boot eval otherwise).
    if !ctx.used_gates.is_empty() {
        let mut hoisted_gates = Vec::new();
        for r in &mut c.resources {
            if !ctx.used_gates.contains(&r.name) {
                continue;
            }
            if let Some(gate_expr) = r.gate.take() {
                let gname = format!("__gate_{}", r.name);
                if !c.derives.iter().any(|d| d.name == gname) {
                    hoisted_gates.push(Binding {
                        name: gname.clone(),
                        expr: gate_expr,
                        span: r.span,
                    });
                }
                r.gate = Some(Expr::Ident(gname, r.span));
            }
        }
        c.derives.extend(hoisted_gates);
    }
}

impl OutcomeCtx<'_> {
    /// Whether the call of `operation` at `span` is of something that its author declared.
    fn hides_operation(&self, span: Span) -> bool {
        (self.store_operations.get(&span).copied()).unwrap_or(self.operation_declared)
    }

    /// The request whose status `name` asks for.
    fn request(&self, name: &str) -> String {
        self.requests.get(name).map_or(name, String::as_str).into()
    }

    fn name_request(&self, target: &mut String) {
        if !self.shadowed.contains(target.as_str()) {
            *target = self.request(target);
        }
    }
}

fn outcome_subject_for(subject: &Expr, ctx: &mut OutcomeCtx) -> Option<Box<OutcomeSubject>> {
    let Expr::Ident(name, _) = subject else {
        return None;
    };
    if ctx.shadowed.contains(name.as_str()) {
        return None;
    }
    if let Some(gate) = ctx.res_gates.get(name.as_str()).cloned() {
        if gate.is_some() {
            ctx.used_gates.insert(name.clone());
        }
        return Some(Box::new(OutcomeSubject {
            name: ctx.request(name),
            is_mutation: false,
            gate: gate.map(Box::new),
        }));
    }
    if ctx.muts.contains(name.as_str()) {
        return Some(Box::new(OutcomeSubject {
            name: name.clone(),
            is_mutation: true,
            gate: None,
        }));
    }
    None
}

fn rewrite_outcome_expr(e: &mut Expr, ctx: &mut OutcomeCtx) {
    match e {
        Expr::Member(obj, field, span) => {
            let sp = *span;
            if let Expr::Ident(name, nspan) = obj.as_ref() {
                let nspan = *nspan;
                let name = name.clone();
                if !ctx.shadowed.contains(name.as_str()) {
                    if let Some(gate) = ctx.res_gates.get(name.as_str()).cloned() {
                        let (has_ok_field, has_err_field) = ctx
                            .res_shape_fields
                            .get(name.as_str())
                            .copied()
                            .unwrap_or((false, false));
                        if field == "ok" && !has_ok_field {
                            if gate.is_some() {
                                ctx.used_gates.insert(name.clone());
                            }
                            let ready = resource_ok_cond(&ctx.request(&name), gate.as_ref(), nspan);
                            *e = Expr::Ternary(
                                Box::new(ready),
                                Box::new(Expr::Some(Box::new(Expr::Ident(name, nspan)), sp)),
                                Box::new(Expr::None(sp)),
                                sp,
                            );
                            return;
                        }
                        if field == "err" && !has_err_field {
                            let name = ctx.request(&name);
                            *e = Expr::Call(
                                "failure".into(),
                                vec![Expr::Ident(name, nspan)].into(),
                                sp,
                            );
                            return;
                        }
                    } else if ctx.muts.contains(name.as_str()) {
                        if field == "ok" {
                            *e = Expr::Ident(name, nspan);
                            return;
                        }
                        if field == "err" {
                            *e = Expr::Call(
                                "failure".into(),
                                vec![Expr::Ident(name, nspan)].into(),
                                sp,
                            );
                            return;
                        }
                    }
                }
            }
            rewrite_outcome_expr(obj, ctx);
        }
        Expr::OutcomeIs {
            subject,
            variant,
            span,
        } => {
            let sp = *span;
            let variant = *variant;
            if let Expr::Ident(name, nspan) = subject.as_ref() {
                let nspan = *nspan;
                let name = name.clone();
                if !ctx.shadowed.contains(name.as_str()) {
                    if let Some(gate) = ctx.res_gates.get(name.as_str()).cloned() {
                        if gate.is_some()
                            && matches!(variant, OutcomeVariant::Ok | OutcomeVariant::Idle)
                        {
                            ctx.used_gates.insert(name.clone());
                        }
                        *e = lower_resource_outcome_is(
                            &ctx.request(&name),
                            gate.as_ref(),
                            variant,
                            nspan,
                            sp,
                        );
                        return;
                    }
                    if ctx.muts.contains(name.as_str()) {
                        *e = lower_mutation_outcome_is(&name, variant, nspan, sp);
                        return;
                    }
                }
            }
            // Leave non-resource/shadowed `OutcomeIs` intact so `contract-types` refuses
            // it loudly with `type-outcome-subject` (`LLP 1223.001` D6).
            rewrite_outcome_expr(subject, ctx);
        }
        Expr::EnumMatch {
            subject,
            outcome,
            arms,
            ..
        } => {
            if outcome.is_none() {
                *outcome = outcome_subject_for(subject, ctx);
            }
            rewrite_outcome_expr(subject, ctx);
            for arm in arms {
                let mut added = Vec::new();
                for b in arm.pattern.bindings() {
                    if b != "_" && ctx.shadowed.insert(b.clone()) {
                        added.push(b.clone());
                    }
                }
                rewrite_outcome_expr(&mut arm.body, ctx);
                for b in added {
                    ctx.shadowed.remove(&b);
                }
            }
        }
        Expr::Match {
            subject,
            var,
            some,
            none,
            ..
        } => {
            rewrite_outcome_expr(subject, ctx);
            let inserted = ctx.shadowed.insert(var.clone());
            rewrite_outcome_expr(some, ctx);
            if inserted {
                ctx.shadowed.remove(var);
            }
            rewrite_outcome_expr(none, ctx);
        }
        Expr::Let {
            name, value, body, ..
        } => {
            rewrite_outcome_expr(value, ctx);
            let inserted = ctx.shadowed.insert(name.clone());
            rewrite_outcome_expr(body, ctx);
            if inserted {
                ctx.shadowed.remove(name);
            }
        }
        Expr::Arrow { params, body, .. } => {
            let mut added = Vec::new();
            for p in params {
                if ctx.shadowed.insert(p.clone()) {
                    added.push(p.clone());
                }
            }
            rewrite_outcome_expr(body, ctx);
            for p in added {
                ctx.shadowed.remove(&p);
            }
        }
        Expr::Call(call, args, span) if STATUS_CALLS.contains(&call.as_str()) => {
            if let [Expr::Ident(input, at)] = args.as_slice() {
                if ctx.inputs.contains(input)
                    && !ctx.shadowed.contains(input)
                    && matches!(call.as_str(), "pending" | "failed" | "failure" | "current")
                {
                    let status =
                        crate::inline::status::parameter(&ctx.component, input, call, *span);
                    *e = Expr::Ident(status.name.clone(), *at);
                    ctx.statuses.entry(status.name.clone()).or_insert(status);
                    return;
                }
            }
            if let [Expr::Ident(target, _), ..] = args.as_mut_slice() {
                ctx.name_request(target);
            }
            for a in args {
                rewrite_outcome_expr(a, ctx);
            }
        }
        Expr::Call(name, args, span)
            if name == "operation"
                && !ctx.hides_operation(*span)
                && !ctx.shadowed.contains(name) =>
        {
            if let [Expr::Ident(target, at)] = args.as_slice() {
                *e = Expr::Ident(crate::operation_slot(target), *at);
            }
        }
        Expr::Call(_, args, _) | Expr::List(args, _) | Expr::EnumVariant { args, .. } => {
            for a in args {
                rewrite_outcome_expr(a, ctx);
            }
        }
        Expr::RecordUpdate { base, fields, .. } => {
            rewrite_outcome_expr(base, ctx);
            for a in fields {
                rewrite_outcome_expr(a, ctx);
            }
        }
        Expr::Template(parts, _) => {
            for p in parts {
                if let TemplatePart::Expr(inner) = p {
                    rewrite_outcome_expr(inner, ctx);
                }
            }
        }
        Expr::Some(inner, _)
        | Expr::Unary(_, inner, _)
        | Expr::NamedArg(_, inner, _)
        | Expr::ParseId { expr: inner, .. }
        | Expr::Typed(inner, _, _) => rewrite_outcome_expr(inner, ctx),
        Expr::Binary(_, a, b, _) => {
            rewrite_outcome_expr(a, ctx);
            rewrite_outcome_expr(b, ctx);
        }
        Expr::Ternary(c, a, b, _) => {
            rewrite_outcome_expr(c, ctx);
            rewrite_outcome_expr(a, ctx);
            rewrite_outcome_expr(b, ctx);
        }
        Expr::Number(..)
        | Expr::Str(..)
        | Expr::Bool(..)
        | Expr::None(_)
        | Expr::Hole(_)
        | Expr::Ident(..) => {}
    }
}

fn lower_resource_outcome_is(
    name: &str,
    gate: Option<&Expr>,
    variant: OutcomeVariant,
    nspan: Span,
    sp: Span,
) -> Expr {
    match variant {
        OutcomeVariant::Pending => Expr::Call(
            "pending".into(),
            vec![Expr::Ident(name.into(), nspan)].into(),
            sp,
        ),
        OutcomeVariant::Failed => Expr::Call(
            "failed".into(),
            vec![Expr::Ident(name.into(), nspan)].into(),
            sp,
        ),
        OutcomeVariant::Ok => resource_ok_cond(name, gate, sp),
        OutcomeVariant::Idle => match gate {
            Some(g) => Expr::Unary(UnOp::Not, Box::new(g.clone()), sp),
            None => Expr::Bool(false, sp),
        },
    }
}

fn lower_mutation_outcome_is(name: &str, variant: OutcomeVariant, nspan: Span, sp: Span) -> Expr {
    let is_some = Expr::Match {
        subject: Box::new(Expr::Ident(name.into(), nspan)),
        var: "__v".into(),
        some: Box::new(Expr::Bool(true, sp)),
        none: Box::new(Expr::Bool(false, sp)),
        span: sp,
    };
    let not_pend = Expr::Unary(
        UnOp::Not,
        Box::new(Expr::Call(
            "pending".into(),
            vec![Expr::Ident(name.into(), nspan)].into(),
            sp,
        )),
        sp,
    );
    let not_fail = Expr::Unary(
        UnOp::Not,
        Box::new(Expr::Call(
            "failed".into(),
            vec![Expr::Ident(name.into(), nspan)].into(),
            sp,
        )),
        sp,
    );
    let settled = Expr::Binary(BinOp::And, Box::new(not_pend), Box::new(not_fail), sp);
    match variant {
        OutcomeVariant::Pending => Expr::Call(
            "pending".into(),
            vec![Expr::Ident(name.into(), nspan)].into(),
            sp,
        ),
        OutcomeVariant::Failed => Expr::Call(
            "failed".into(),
            vec![Expr::Ident(name.into(), nspan)].into(),
            sp,
        ),
        OutcomeVariant::Ok => Expr::Binary(BinOp::And, Box::new(settled), Box::new(is_some), sp),
        OutcomeVariant::Idle => Expr::Binary(
            BinOp::And,
            Box::new(settled),
            Box::new(Expr::Unary(UnOp::Not, Box::new(is_some), sp)),
            sp,
        ),
    }
}

fn resource_ok_cond(name: &str, gate: Option<&Expr>, sp: Span) -> Expr {
    let not_pend = Expr::Unary(
        UnOp::Not,
        Box::new(Expr::Call(
            "pending".into(),
            vec![Expr::Ident(name.to_string(), sp)].into(),
            sp,
        )),
        sp,
    );
    let not_fail = Expr::Unary(
        UnOp::Not,
        Box::new(Expr::Call(
            "failed".into(),
            vec![Expr::Ident(name.to_string(), sp)].into(),
            sp,
        )),
        sp,
    );
    let ready = Expr::Binary(BinOp::And, Box::new(not_pend), Box::new(not_fail), sp);
    match gate {
        Some(g) => Expr::Binary(BinOp::And, Box::new(g.clone()), Box::new(ready), sp),
        None => ready,
    }
}

fn rewrite_outcome_stmts(stmts: &mut [Stmt], ctx: &mut OutcomeCtx) {
    let mut block_added = Vec::new();
    for s in stmts {
        if let Stmt::Send { key: Some(key), .. } = s {
            rewrite_outcome_expr(key, ctx);
        }
        match s {
            Stmt::Let { name, expr, .. } => {
                rewrite_outcome_expr(expr, ctx);
                if ctx.shadowed.insert(name.clone()) {
                    block_added.push(name.clone());
                }
            }
            Stmt::Assign { expr, .. } => {
                rewrite_outcome_expr(expr, ctx);
            }
            Stmt::Command { args, .. } | Stmt::Send { args, .. } => {
                for a in args {
                    rewrite_outcome_expr(a, ctx);
                }
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                ..
            } => {
                rewrite_outcome_expr(cond, ctx);
                rewrite_outcome_stmts(then, ctx);
                rewrite_outcome_stmts(otherwise, ctx);
            }
            Stmt::Match {
                subject,
                some,
                none,
                ..
            } => {
                rewrite_outcome_expr(subject, ctx);
                let inserted = ctx.shadowed.insert(some.0.clone());
                rewrite_outcome_stmts(&mut some.1, ctx);
                if inserted {
                    ctx.shadowed.remove(&some.0);
                }
                rewrite_outcome_stmts(none, ctx);
            }
            Stmt::MatchArms {
                subject,
                outcome,
                arms,
                ..
            } => {
                if outcome.is_none() {
                    *outcome = outcome_subject_for(subject, ctx);
                }
                rewrite_outcome_expr(subject, ctx);
                for arm in arms {
                    let mut added = Vec::new();
                    for b in arm.pattern.bindings() {
                        if b != "_" && ctx.shadowed.insert(b.clone()) {
                            added.push(b.clone());
                        }
                    }
                    rewrite_outcome_stmts(&mut arm.body, ctx);
                    for b in added {
                        ctx.shadowed.remove(&b);
                    }
                }
            }
            Stmt::Call { args, body, .. } => {
                for a in args {
                    rewrite_outcome_expr(a, ctx);
                }
                rewrite_outcome_stmts(body, ctx);
            }
            // An action parameter does not shadow what `refresh` names.
            Stmt::Refresh { target, .. } => *target = ctx.request(target),
            Stmt::More { target, .. } | Stmt::Retry { target, .. } => ctx.name_request(target),
        }
    }
    for n in block_added {
        ctx.shadowed.remove(&n);
    }
}

fn rewrite_outcome_nodes(nodes: &mut [Node], ctx: &mut OutcomeCtx) {
    for n in nodes {
        match n {
            Node::Element {
                tag,
                positional,
                attrs,
                children,
                ..
            } => {
                for p in positional {
                    rewrite_outcome_expr(p, ctx);
                }
                for a in attrs {
                    if a.name == "surface" && tag != "canvas" {
                        rewrite_outcome_expr(&mut a.value, ctx);
                        continue;
                    }
                    a.value = crate::inline::map_attr_value(a, |value| {
                        let mut value = value.clone();
                        rewrite_outcome_expr(&mut value, ctx);
                        value
                    });
                }
                rewrite_outcome_nodes(children, ctx);
            }
            Node::Use { args, children, .. } => {
                for a in args {
                    rewrite_outcome_expr(&mut a.value, ctx);
                }
                rewrite_outcome_nodes(children, ctx);
            }
            Node::When {
                cond,
                then,
                otherwise,
                ..
            } => {
                rewrite_outcome_expr(cond, ctx);
                rewrite_outcome_nodes(then, ctx);
                rewrite_outcome_nodes(otherwise, ctx);
            }
            Node::Each {
                var,
                index,
                list,
                key,
                body,
                ..
            } => {
                rewrite_outcome_expr(list, ctx);
                let mut added = Vec::new();
                if ctx.shadowed.insert(var.clone()) {
                    added.push(var.clone());
                }
                if let Some(idx) = index {
                    if ctx.shadowed.insert(idx.clone()) {
                        added.push(idx.clone());
                    }
                }
                rewrite_outcome_expr(key, ctx);
                rewrite_outcome_nodes(body, ctx);
                for b in added {
                    ctx.shadowed.remove(&b);
                }
            }
            Node::Match {
                subject,
                some,
                none,
                ..
            } => {
                rewrite_outcome_expr(subject, ctx);
                let inserted = ctx.shadowed.insert(some.0.clone());
                rewrite_outcome_nodes(&mut some.1, ctx);
                if inserted {
                    ctx.shadowed.remove(&some.0);
                }
                rewrite_outcome_nodes(none, ctx);
            }
            Node::MatchArms {
                subject,
                outcome,
                arms,
                ..
            } => {
                if outcome.is_none() {
                    *outcome = outcome_subject_for(subject, ctx);
                }
                rewrite_outcome_expr(subject, ctx);
                for arm in arms {
                    let mut added = Vec::new();
                    for b in arm.pattern.bindings() {
                        if b != "_" && ctx.shadowed.insert(b.clone()) {
                            added.push(b.clone());
                        }
                    }
                    rewrite_outcome_nodes(&mut arm.body, ctx);
                    for b in added {
                        ctx.shadowed.remove(&b);
                    }
                }
            }
            Node::Let {
                name, value, body, ..
            } => {
                rewrite_outcome_expr(value, ctx);
                let inserted = ctx.shadowed.insert(name.clone());
                rewrite_outcome_nodes(body, ctx);
                if inserted {
                    ctx.shadowed.remove(name);
                }
            }
            Node::WithStyle { attrs, body, .. } => {
                for a in attrs {
                    a.value = crate::inline::map_attr_value(a, |value| {
                        let mut value = value.clone();
                        rewrite_outcome_expr(&mut value, ctx);
                        value
                    });
                }
                rewrite_outcome_nodes(body, ctx);
            }
            Node::Section {
                attrs, when, body, ..
            } => {
                for a in attrs {
                    a.value = crate::inline::map_attr_value(a, |value| {
                        let mut value = value.clone();
                        rewrite_outcome_expr(&mut value, ctx);
                        value
                    });
                }
                if let Some(w) = when {
                    rewrite_outcome_expr(w, ctx);
                }
                rewrite_outcome_nodes(body, ctx);
            }
            Node::Children { .. } | Node::Empty(_) | Node::Hole(_) | Node::Slot { .. } => {}
        }
    }
}
