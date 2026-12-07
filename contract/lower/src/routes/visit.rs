//! @ref LLP 1038 D7 — bind `PropId::NavigationVisit` when a route element's
//! or navigation root's `navigationKey` value evaluates directly to a committed
//! router `Entry`'s `id` or `name`.

use crate::{expr, prop_row, LowerError, Lowerer, Origin, IMPLIED};
use contract_syntax::{Attr, Expr, TemplatePart};
use contract_types::{Ref, Scope, Ty};
use exact_plan::{asm::Asm, BindingsRow, Opcode, Stdlib};
use std::collections::{BTreeMap, BTreeSet};

/// Committed-router provenance of a region binding (`for` item or `match` some).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RegionOrigin {
    None,
    RouterTab,
    RouterEntry,
}

impl Lowerer<'_> {
    /// @ref LLP 1038 D7 — attach `PropId::NavigationVisit` when a route element's
    /// or navigation root's `navigationKey` evaluates directly to the `id` or `name`
    /// of a live router `Entry` from the committed router slot. Conditional keys
    /// emit `none` on local arms so the host clears `data-exact-visit`.
    pub(crate) fn bind_route_visit(
        &mut self,
        attrs: &[Attr],
        scope: &Scope,
        locals: u16,
        bindings: &mut Vec<BindingsRow>,
        origins: &mut Option<Vec<Origin>>,
    ) {
        let is_nav_root = attrs.iter().any(|a| a.name == "navigationBack");
        if self.types.shapes.routes.is_none() || (!self.nav_place.is_route(attrs) && !is_nav_root) {
            return;
        }
        let (Some(key), Some((entry_id, _))) = (
            attrs.iter().rev().find(|a| a.name == "navigationKey"),
            self.types.shapes.field("Entry", "id"),
        ) else {
            return;
        };
        let visit = {
            let mut eval = VisitEval::new(self);
            match eval.eval(&key.value, scope, None) {
                Val::Key(visit) if !eval.exhausted && !visit.is_never_present() => {
                    eval.finish(visit)
                }
                _ => return,
            }
        };
        let mut asm = Asm::new();
        let mut cur_locals = locals;
        let mut local_map = BTreeMap::new();
        if self
            .emit_visit(
                &visit,
                &mut asm,
                scope,
                &mut cur_locals,
                &mut local_map,
                entry_id as u16,
            )
            .is_err()
        {
            return;
        }
        let code = self.b.code(asm);
        bindings.push(prop_row(
            exact_kernel::PropId::NavigationVisit,
            code,
            IMPLIED,
        ));
        if let Some(origins) = origins {
            origins.resize(bindings.len(), Origin::Tag);
        }
    }

    pub(crate) fn under_region_origin<T>(
        &mut self,
        origin: RegionOrigin,
        lower: impl FnOnce(&mut Self) -> T,
    ) -> T {
        self.region_origins.push(origin);
        let out = lower(self);
        self.region_origins.pop();
        out
    }

    pub(crate) fn list_item_origin(&self, list: &Expr, scope: &Scope) -> RegionOrigin {
        if self.types.shapes.routes.is_none() {
            return RegionOrigin::None;
        }
        let mut eval = VisitEval::new(self);
        match eval.eval(list, scope, None) {
            Val::EntryList if !eval.exhausted => RegionOrigin::RouterEntry,
            Val::TabList if !eval.exhausted => RegionOrigin::RouterTab,
            _ => RegionOrigin::None,
        }
    }

    pub(crate) fn option_item_origin(&self, subject: &Expr, scope: &Scope) -> RegionOrigin {
        if self.types.shapes.routes.is_none() {
            return RegionOrigin::None;
        }
        let mut eval = VisitEval::new(self);
        match eval.eval(subject, scope, None) {
            Val::EntryOpt if !eval.exhausted => RegionOrigin::RouterEntry,
            Val::TabOpt if !eval.exhausted => RegionOrigin::RouterTab,
            _ => RegionOrigin::None,
        }
    }

    fn emit_visit(
        &mut self,
        visit: &VisitExpr,
        asm: &mut Asm,
        scope: &Scope,
        locals: &mut u16,
        local_map: &mut BTreeMap<usize, u16>,
        entry_id: u16,
    ) -> Result<(), LowerError> {
        match visit {
            VisitExpr::None | VisitExpr::Opaque => {
                asm.simple(Opcode::None);
                Ok(())
            }
            VisitExpr::TopEntry => {
                asm.load_slot(self.slots[0]);
                asm.call(Stdlib::Top);
                asm.field(entry_id);
                Ok(())
            }
            VisitExpr::RefEntry(r) => {
                match *r {
                    Ref::Slot(i) => {
                        asm.load_slot(self.slots[i as usize]);
                    }
                    Ref::Derive(i) => {
                        asm.load_derive(self.derives[i as usize]);
                    }
                    Ref::Resource(i) => {
                        asm.load_resource(self.resources[i as usize]);
                    }
                    Ref::Mutation(i) => {
                        asm.load_slot(self.mutation_slots[i as usize]);
                    }
                    Ref::Param(i) => {
                        asm.load_param(i as u16);
                    }
                    Ref::Item(d) => {
                        asm.load_item(d as u16);
                    }
                    Ref::Bound(d) => {
                        asm.load_bound(d as u16);
                    }
                    Ref::Local(i) => {
                        asm.load_local(i as u16);
                    }
                    _ => {
                        asm.simple(Opcode::None);
                        return Ok(());
                    }
                }
                asm.field(entry_id);
                Ok(())
            }
            VisitExpr::LocalEntry(tag) => {
                asm.load_local(local_map[tag]);
                asm.field(entry_id);
                Ok(())
            }
            VisitExpr::LocalId(tag) => {
                asm.load_local(local_map[tag]);
                Ok(())
            }
            VisitExpr::InRoot(inner) => {
                let root_scope = self.sharing.root_scope.clone();
                self.emit_visit(inner, asm, &root_scope, locals, local_map, entry_id)
            }
            VisitExpr::Let { binds, is_fn, body } => {
                let base = *locals;
                let mut inner = if *is_fn {
                    Scope::default()
                } else {
                    scope.clone()
                };
                let mut added_tags = Vec::new();
                let mut expr_frame = Vec::new();
                for bind in binds {
                    match bind {
                        Bind::Expr { name, value, ty } => {
                            let inferred = expr::compile(self, asm, value, scope, locals)?;
                            asm.bind_local();
                            let slot = *locals;
                            *locals += 1;
                            expr_frame.push((
                                name.clone(),
                                Ref::Local(slot as u32),
                                ty.clone().unwrap_or(inferred),
                            ));
                        }
                        Bind::Visit { tag, value } => {
                            self.emit_visit(value, asm, scope, locals, local_map, entry_id)?;
                            asm.bind_local();
                            let slot = *locals;
                            *locals += 1;
                            local_map.insert(*tag, slot);
                            added_tags.push(*tag);
                        }
                    }
                }
                if !expr_frame.is_empty() {
                    inner.push(expr_frame);
                }
                let out = self.emit_visit(body, asm, &inner, locals, local_map, entry_id);
                for tag in added_tags {
                    local_map.remove(&tag);
                }
                while *locals > base {
                    *locals -= 1;
                    asm.drop_local();
                }
                out
            }
            VisitExpr::Ternary { cond, then, else_ } => {
                expr::compile(self, asm, cond, scope, locals)?;
                let otherwise = asm.label();
                let end = asm.label();
                asm.jump_if_false(otherwise);
                self.emit_visit(then, asm, scope, locals, local_map, entry_id)?;
                asm.jump(end);
                asm.place(otherwise);
                self.emit_visit(else_, asm, scope, locals, local_map, entry_id)?;
                asm.place(end);
                Ok(())
            }
            VisitExpr::Match {
                subject,
                var,
                local_tag,
                some,
                none,
            } => {
                let bound_ty = match expr::compile(self, asm, subject, scope, locals)? {
                    Ty::Option(t) => *t,
                    _ => Ty::Unknown,
                };
                let is_none = asm.label();
                let end = asm.label();
                asm.jump_if_none(is_none);
                asm.simple(Opcode::Unwrap);
                asm.bind_local();
                let slot = *locals;
                *locals += 1;
                local_map.insert(*local_tag, slot);
                let mut inner = scope.clone();
                inner.push(vec![(var.clone(), Ref::Local(slot as u32), bound_ty)]);
                let some_res = self.emit_visit(some, asm, &inner, locals, local_map, entry_id);
                local_map.remove(local_tag);
                *locals -= 1;
                asm.drop_local();
                some_res?;
                asm.jump(end);
                asm.place(is_none);
                asm.simple(Opcode::Pop);
                self.emit_visit(none, asm, scope, locals, local_map, entry_id)?;
                asm.place(end);
                Ok(())
            }
        }
    }
}

/// Abstract committed-router provenance of a Contract expression.
#[derive(Clone)]
enum Val {
    Other,
    Router,
    TabList,
    Tab,
    EntryList,
    EntryListList,
    EntryOpt,
    TabOpt,
    /// `none`: empty option, which joins with `EntryOpt`/`TabOpt` without losing provenance.
    EmptyOpt,
    /// A committed router `Entry` (conditional arms may yield `VisitExpr::None`).
    Entry(VisitExpr),
    /// A key expression evaluating directly to a committed router `Entry`'s `id` or `name`.
    Key(VisitExpr),
}

/// Residual expression computing `Entry.id` on committed router arms and `none` on local arms.
#[derive(Clone)]
enum VisitExpr {
    None,
    /// Provenance-only marker for a `map` callback's committed `Entry` parameter; never emitted.
    Opaque,
    TopEntry,
    RefEntry(Ref),
    LocalEntry(usize),
    LocalId(usize),
    InRoot(Box<VisitExpr>),
    Let {
        binds: Vec<Bind>,
        is_fn: bool,
        body: Box<VisitExpr>,
    },
    Ternary {
        cond: Expr,
        then: Box<VisitExpr>,
        else_: Box<VisitExpr>,
    },
    Match {
        subject: Expr,
        var: String,
        local_tag: usize,
        some: Box<VisitExpr>,
        none: Box<VisitExpr>,
    },
}

#[derive(Clone)]
enum Bind {
    Expr {
        name: String,
        value: Expr,
        ty: Option<Ty>,
    },
    Visit {
        tag: usize,
        value: VisitExpr,
    },
}

impl VisitExpr {
    fn is_never_present(&self) -> bool {
        match self {
            VisitExpr::None => true,
            VisitExpr::Opaque
            | VisitExpr::TopEntry
            | VisitExpr::RefEntry(_)
            | VisitExpr::LocalEntry(_)
            | VisitExpr::LocalId(_) => false,
            VisitExpr::InRoot(inner) | VisitExpr::Let { body: inner, .. } => {
                inner.is_never_present()
            }
            VisitExpr::Ternary { then, else_, .. } => {
                then.is_never_present() && else_.is_never_present()
            }
            VisitExpr::Match { some, none, .. } => {
                some.is_never_present() && none.is_never_present()
            }
        }
    }

    fn is_always_present(&self) -> bool {
        match self {
            VisitExpr::None | VisitExpr::LocalId(_) => false,
            VisitExpr::Opaque
            | VisitExpr::TopEntry
            | VisitExpr::RefEntry(_)
            | VisitExpr::LocalEntry(_) => true,
            VisitExpr::InRoot(inner) | VisitExpr::Let { body: inner, .. } => {
                inner.is_always_present()
            }
            VisitExpr::Ternary { then, else_, .. } => {
                then.is_always_present() && else_.is_always_present()
            }
            VisitExpr::Match { some, none, .. } => {
                some.is_always_present() && none.is_always_present()
            }
        }
    }

    /// Whether compiling `self` inspects `emit_scope` (conditions, match subjects, or let values).
    fn needs_scope(&self) -> bool {
        match self {
            VisitExpr::None
            | VisitExpr::Opaque
            | VisitExpr::TopEntry
            | VisitExpr::RefEntry(_)
            | VisitExpr::LocalEntry(_)
            | VisitExpr::LocalId(_)
            | VisitExpr::InRoot(_) => false,
            VisitExpr::Let { .. } | VisitExpr::Ternary { .. } | VisitExpr::Match { .. } => true,
        }
    }

    fn uses_tag(&self, target: usize) -> bool {
        match self {
            VisitExpr::LocalEntry(tag) | VisitExpr::LocalId(tag) => *tag == target,
            VisitExpr::None | VisitExpr::Opaque | VisitExpr::TopEntry | VisitExpr::RefEntry(_) => {
                false
            }
            VisitExpr::InRoot(inner) => inner.uses_tag(target),
            VisitExpr::Let { binds, body, .. } => {
                binds.iter().any(|b| match b {
                    Bind::Expr { .. } => false,
                    Bind::Visit { value, .. } => value.uses_tag(target),
                }) || body.uses_tag(target)
            }
            VisitExpr::Ternary { then, else_, .. } => {
                then.uses_tag(target) || else_.uses_tag(target)
            }
            VisitExpr::Match { some, none, .. } => some.uses_tag(target) || none.uses_tag(target),
        }
    }

    fn same_leaf(&self, other: &VisitExpr) -> bool {
        match (self, other) {
            (VisitExpr::None, VisitExpr::None)
            | (VisitExpr::Opaque, VisitExpr::Opaque)
            | (VisitExpr::TopEntry, VisitExpr::TopEntry) => true,
            (VisitExpr::RefEntry(a), VisitExpr::RefEntry(b)) => a == b,
            (VisitExpr::LocalEntry(a), VisitExpr::LocalEntry(b)) => a == b,
            (VisitExpr::LocalId(a), VisitExpr::LocalId(b)) => a == b,
            _ => false,
        }
    }

    fn wrap_in_root(self) -> VisitExpr {
        if self.needs_scope() {
            VisitExpr::InRoot(Box::new(self))
        } else {
            self
        }
    }
}

struct EnvNode<'a> {
    name: &'a str,
    parent: Option<usize>,
    val: Val,
}

struct VisitEval<'a, 'l> {
    l: &'a Lowerer<'l>,
    seen_derives: BTreeSet<u32>,
    derive_cache: BTreeMap<u32, Val>,
    shared_derives: Vec<(usize, VisitExpr)>,
    seen_fns: BTreeSet<&'a str>,
    fn_depth: u32,
    fn_expansions: u32,
    fn_steps: u32,
    exhausted: bool,
    env: Vec<EnvNode<'a>>,
    next_tag: usize,
}

impl<'a, 'l> VisitEval<'a, 'l> {
    fn new(l: &'a Lowerer<'l>) -> Self {
        Self {
            l,
            seen_derives: BTreeSet::new(),
            derive_cache: BTreeMap::new(),
            shared_derives: Vec::new(),
            seen_fns: BTreeSet::new(),
            fn_depth: 0,
            fn_expansions: 0,
            fn_steps: 0,
            exhausted: false,
            env: Vec::new(),
            next_tag: 0,
        }
    }

    fn finish(self, visit: VisitExpr) -> VisitExpr {
        if self.shared_derives.is_empty() {
            return visit;
        }
        let mut needed = BTreeSet::new();
        for &(tag, _) in &self.shared_derives {
            if visit.uses_tag(tag) {
                needed.insert(tag);
            }
        }
        for &(tag, ref expr) in self.shared_derives.iter().rev() {
            if needed.contains(&tag) {
                for &(dep, _) in &self.shared_derives {
                    if expr.uses_tag(dep) {
                        needed.insert(dep);
                    }
                }
            }
        }
        if needed.is_empty() {
            return visit;
        }
        let mut used: Vec<(usize, VisitExpr)> = self
            .shared_derives
            .into_iter()
            .filter(|(tag, _)| needed.contains(tag))
            .collect();
        if let VisitExpr::LocalId(tag) = visit {
            if used.last().is_some_and(|(last, _)| *last == tag) {
                let (_, body) = used.pop().unwrap();
                if used.is_empty() {
                    return body;
                }
                return VisitExpr::Let {
                    binds: used
                        .into_iter()
                        .map(|(tag, value)| Bind::Visit { tag, value })
                        .collect(),
                    is_fn: false,
                    body: Box::new(body),
                };
            }
        }
        VisitExpr::Let {
            binds: used
                .into_iter()
                .map(|(tag, value)| Bind::Visit { tag, value })
                .collect(),
            is_fn: false,
            body: Box::new(visit),
        }
    }

    fn fresh_tag(&mut self) -> usize {
        let tag = self.next_tag;
        self.next_tag += 1;
        tag
    }

    fn push_env(&mut self, name: &'a str, parent: Option<usize>, val: Val) -> usize {
        let id = self.env.len();
        self.env.push(EnvNode { name, parent, val });
        id
    }

    fn find_env(&self, name: &str, mut head: Option<usize>) -> Option<&Val> {
        while let Some(id) = head {
            if self.env[id].name == name {
                return Some(&self.env[id].val);
            }
            head = self.env[id].parent;
        }
        None
    }

    fn region_origin(&self, depth: u32) -> RegionOrigin {
        self.l
            .region_origins
            .len()
            .checked_sub(1 + depth as usize)
            .map(|i| self.l.region_origins[i])
            .unwrap_or(RegionOrigin::None)
    }

    fn eval(&mut self, expr: &'a Expr, scope: &Scope, env: Option<usize>) -> Val {
        if self.exhausted {
            return Val::Other;
        }
        if self.fn_depth > 0 {
            if self.fn_steps >= expr::MAX_FN_STEPS {
                self.exhausted = true;
                return Val::Other;
            }
            self.fn_steps += 1;
        }
        match expr {
            Expr::Number(..)
            | Expr::Str(..)
            | Expr::Bool(..)
            | Expr::Unary(..)
            | Expr::Binary(..)
            | Expr::Arrow { .. } => Val::Other,
            Expr::None(..) => Val::EmptyOpt,
            Expr::Typed(inner, _, _) | Expr::NamedArg(_, inner, _) => self.eval(inner, scope, env),
            Expr::Template(parts, _) => {
                // Only a single-interpolation template (`${e.id}`, `${entry}`) forwards its value;
                // any surrounding literal text produces a composite key, never a router visit.
                let mut single = None;
                for part in parts {
                    match part {
                        TemplatePart::Text(s) if s.is_empty() => {}
                        TemplatePart::Expr(inner) if single.is_none() => single = Some(inner),
                        _ => return Val::Other,
                    }
                }
                single.map_or(Val::Other, |inner| self.eval(inner, scope, env))
            }
            Expr::List(items, _) => {
                if items.is_empty() {
                    return Val::Other;
                }
                let mut all_entries = true;
                let mut all_tabs = true;
                for item in items {
                    match self.eval(item, scope, env) {
                        Val::Entry(v) if v.is_always_present() => all_tabs = false,
                        Val::Tab => all_entries = false,
                        _ => return Val::Other,
                    }
                }
                if all_entries {
                    Val::EntryList
                } else if all_tabs {
                    Val::TabList
                } else {
                    Val::Other
                }
            }
            Expr::Some(inner, _) => match self.eval(inner, scope, env) {
                Val::Entry(v) if v.is_always_present() => Val::EntryOpt,
                Val::Tab => Val::TabOpt,
                _ => Val::Other,
            },
            Expr::Member(obj, field, _) => match (self.eval(obj, scope, env), field.as_str()) {
                (Val::Router, "tabs") => Val::TabList,
                (Val::Tab, "stack") => Val::EntryList,
                (Val::Entry(v), "id" | "name") => Val::Key(v),
                _ => Val::Other,
            },
            Expr::Ident(name, _) => {
                if let Some(val) = self.find_env(name, env) {
                    return val.clone();
                }
                let Some((r, ty)) = scope.lookup(name) else {
                    return Val::Other;
                };
                match r {
                    Ref::Slot(0) if matches!(ty, Ty::Record(s) if s == "Router") => Val::Router,
                    Ref::Item(d) | Ref::Bound(d) => match self.region_origin(d) {
                        RegionOrigin::RouterEntry => Val::Entry(VisitExpr::RefEntry(r)),
                        RegionOrigin::RouterTab => Val::Tab,
                        RegionOrigin::None => Val::Other,
                    },
                    Ref::Derive(i) => {
                        if let Some(cached) = self.derive_cache.get(&i) {
                            return cached.clone();
                        }
                        if !self.seen_derives.insert(i) {
                            return Val::Other;
                        }
                        // Each root derive compiles under its own `FnBudget` in `expr::compile`,
                        // so analyze it with a fresh budget and restore the caller's after.
                        let saved = (self.fn_depth, self.fn_expansions, self.fn_steps);
                        (self.fn_depth, self.fn_expansions, self.fn_steps) = (0, 0, 0);
                        let body = &self.l.root.derives[i as usize].expr;
                        let root_scope = self.l.sharing.root_scope.clone();
                        let val = self.eval(body, &root_scope, None);
                        (self.fn_depth, self.fn_expansions, self.fn_steps) = saved;
                        self.seen_derives.remove(&i);
                        if self.exhausted {
                            return Val::Other;
                        }
                        let summary = match val {
                            Val::Entry(v) if v.is_always_present() => {
                                Val::Entry(VisitExpr::RefEntry(Ref::Derive(i)))
                            }
                            Val::Entry(v) if v.needs_scope() => {
                                let tag = self.fresh_tag();
                                self.shared_derives.push((tag, v.wrap_in_root()));
                                Val::Entry(VisitExpr::LocalId(tag))
                            }
                            Val::Key(v) if v.needs_scope() => {
                                let tag = self.fresh_tag();
                                self.shared_derives.push((tag, v.wrap_in_root()));
                                Val::Key(VisitExpr::LocalId(tag))
                            }
                            other => other,
                        };
                        self.derive_cache.insert(i, summary.clone());
                        summary
                    }
                    _ => Val::Other,
                }
            }
            Expr::Call(name, args, _) => self.eval_call(name, args, scope, env),
            Expr::Ternary(cond, a, b, _) => {
                let va = self.eval(a, scope, env);
                let vb = self.eval(b, scope, env);
                join_branch(va, vb, |ta, tb| VisitExpr::Ternary {
                    cond: (**cond).clone(),
                    then: Box::new(ta),
                    else_: Box::new(tb),
                })
            }
            Expr::Match {
                subject,
                var,
                some,
                none,
                ..
            } => {
                let vs = self.eval(subject, scope, env);
                let tag = self.fresh_tag();
                let bound = match vs {
                    Val::EntryOpt => Val::Entry(VisitExpr::LocalEntry(tag)),
                    Val::TabOpt => Val::Tab,
                    _ => Val::Other,
                };
                let some_env = self.push_env(var, env, bound);
                let va = self.eval(some, scope, Some(some_env));
                let vb = self.eval(none, scope, env);
                join_branch(va, vb, |ta, tb| VisitExpr::Match {
                    subject: (**subject).clone(),
                    var: var.clone(),
                    local_tag: tag,
                    some: Box::new(ta),
                    none: Box::new(tb),
                })
            }
            Expr::Let {
                name, value, body, ..
            } => {
                let vv = self.eval(value, scope, env);
                let (bound, pending_visit) = self.bind_val(vv);
                let inner_env = self.push_env(name, env, bound);
                let vb = self.eval(body, scope, Some(inner_env));
                let expr_bind = Bind::Expr {
                    name: name.clone(),
                    value: (**value).clone(),
                    ty: None,
                };
                wrap_let(
                    vb,
                    vec![expr_bind],
                    pending_visit.into_iter().collect(),
                    false,
                )
            }
        }
    }

    fn eval_call(
        &mut self,
        name: &'a str,
        args: &'a [Expr],
        scope: &Scope,
        env: Option<usize>,
    ) -> Val {
        if let Some((f, shared)) = self.l.fns.get(name).copied() {
            if args.len() != f.params.len() {
                return Val::Other;
            }
            // Share `expr::compile`'s exact depth and work limits so any `fn` chain ordinary
            // lowering accepts is analyzed completely, with no partial branch exhaustion.
            if self.fn_depth > expr::MAX_FN_DEPTH {
                self.exhausted = true;
                return Val::Other;
            }
            let param_tys = self
                .l
                .types
                .shapes
                .fns
                .get(name)
                .map(|(tys, _)| tys.as_slice());
            // Evaluate arguments in the caller before marking `name` active so nested calls
            // such as `sameRouter(sameRouter(nav))` are not mistaken for recursion.
            let mut fn_env = None;
            let mut expr_binds = Vec::with_capacity(args.len());
            let mut visit_binds = Vec::new();
            for (i, (param, arg)) in f.params.iter().zip(args).enumerate() {
                let vv = self.eval(arg, scope, env);
                if self.exhausted {
                    return Val::Other;
                }
                let (bound, pending) = self.bind_val(vv);
                fn_env = Some(self.push_env(&param.name, fn_env, bound));
                expr_binds.push(Bind::Expr {
                    name: param.name.clone(),
                    value: arg.clone(),
                    ty: param_tys.and_then(|tys| tys.get(i).cloned()),
                });
                if let Some(bind) = pending {
                    visit_binds.push(bind);
                }
            }
            if self.fn_depth == 0 {
                self.fn_expansions = 0;
                self.fn_steps = 0;
            }
            if self.fn_expansions >= expr::MAX_FN_EXPANSIONS {
                self.exhausted = true;
                return Val::Other;
            }
            if !self.seen_fns.insert(name) {
                return Val::Other;
            }
            self.fn_expansions += 1;
            self.fn_depth += 1;
            let empty = Scope::default();
            let result = self.eval(shared, &empty, fn_env);
            self.fn_depth -= 1;
            self.seen_fns.remove(name);
            return wrap_let(result, expr_binds, visit_binds, true);
        }
        match (name, args) {
            ("top", [r]) => match self.eval(r, scope, env) {
                Val::Router => Val::Entry(VisitExpr::TopEntry),
                _ => Val::Other,
            },
            ("stack", [r]) => match self.eval(r, scope, env) {
                Val::Router => Val::EntryList,
                _ => Val::Other,
            },
            ("toString", [x]) => match self.eval(x, scope, env) {
                Val::Key(v) => Val::Key(v),
                _ => Val::Other,
            },
            ("filter" | "slice" | "sortBy", [xs, ..]) => match self.eval(xs, scope, env) {
                v @ (Val::EntryList | Val::TabList) => v,
                _ => Val::Other,
            },
            ("concat", [a, b]) => match (self.eval(a, scope, env), self.eval(b, scope, env)) {
                (Val::EntryList, Val::EntryList) => Val::EntryList,
                (Val::TabList, Val::TabList) => Val::TabList,
                _ => Val::Other,
            },
            ("first", [xs]) | ("at", [xs, _]) => match self.eval(xs, scope, env) {
                Val::EntryList => Val::EntryOpt,
                Val::TabList => Val::TabOpt,
                _ => Val::Other,
            },
            ("map", [xs, Expr::Arrow { params, body, .. }]) if !params.is_empty() => {
                let item = match self.eval(xs, scope, env) {
                    Val::TabList => Val::Tab,
                    Val::EntryList => Val::Entry(VisitExpr::Opaque),
                    _ => return Val::Other,
                };
                let mut cb_env = env;
                for (i, param) in params.iter().enumerate() {
                    cb_env = Some(self.push_env(
                        param,
                        cb_env,
                        if i == 0 { item.clone() } else { Val::Other },
                    ));
                }
                match self.eval(body, scope, cb_env) {
                    Val::Entry(v) if v.is_always_present() => Val::EntryList,
                    Val::Tab => Val::TabList,
                    Val::EntryList => Val::EntryListList,
                    _ => Val::Other,
                }
            }
            ("flat", [xs]) => match self.eval(xs, scope, env) {
                Val::EntryListList => Val::EntryList,
                _ => Val::Other,
            },
            _ => Val::Other,
        }
    }

    /// Eagerly bind a conditional `Entry`/`Key` value to a fresh tag at its `let` or call site
    /// so its conditions evaluate in the caller's scope and cannot be shadowed inside the body.
    fn bind_val(&mut self, val: Val) -> (Val, Option<(usize, VisitExpr)>) {
        match val {
            Val::Entry(v) if v.needs_scope() => {
                let tag = self.fresh_tag();
                (Val::Entry(VisitExpr::LocalId(tag)), Some((tag, v)))
            }
            Val::Key(v) if v.needs_scope() => {
                let tag = self.fresh_tag();
                (Val::Key(VisitExpr::LocalId(tag)), Some((tag, v)))
            }
            other => (other, None),
        }
    }
}

fn join_branch(va: Val, vb: Val, build: impl FnOnce(VisitExpr, VisitExpr) -> VisitExpr) -> Val {
    match (va, vb) {
        (Val::Router, Val::Router) => Val::Router,
        (Val::TabList, Val::TabList) => Val::TabList,
        (Val::Tab, Val::Tab) => Val::Tab,
        (Val::EntryList, Val::EntryList) => Val::EntryList,
        (Val::EntryListList, Val::EntryListList) => Val::EntryListList,
        (Val::EntryOpt, Val::EntryOpt)
        | (Val::EntryOpt, Val::EmptyOpt)
        | (Val::EmptyOpt, Val::EntryOpt) => Val::EntryOpt,
        (Val::TabOpt, Val::TabOpt)
        | (Val::TabOpt, Val::EmptyOpt)
        | (Val::EmptyOpt, Val::TabOpt) => Val::TabOpt,
        (Val::EmptyOpt, Val::EmptyOpt) => Val::EmptyOpt,
        (Val::Entry(a), Val::Entry(b)) => Val::Entry(join_visit(a, b, build)),
        (Val::Entry(a), Val::Other) => Val::Entry(join_visit(a, VisitExpr::None, build)),
        (Val::Other, Val::Entry(b)) => Val::Entry(join_visit(VisitExpr::None, b, build)),
        (Val::Key(a), Val::Key(b)) => Val::Key(join_visit(a, b, build)),
        (Val::Key(a), Val::Other) => Val::Key(join_visit(a, VisitExpr::None, build)),
        (Val::Other, Val::Key(b)) => Val::Key(join_visit(VisitExpr::None, b, build)),
        _ => Val::Other,
    }
}

fn join_visit(
    a: VisitExpr,
    b: VisitExpr,
    build: impl FnOnce(VisitExpr, VisitExpr) -> VisitExpr,
) -> VisitExpr {
    if a.is_never_present() && b.is_never_present() {
        VisitExpr::None
    } else if a.same_leaf(&b) {
        a
    } else {
        build(a, b)
    }
}

fn wrap_let(
    result: Val,
    expr_binds: Vec<Bind>,
    visit_binds: Vec<(usize, VisitExpr)>,
    is_fn: bool,
) -> Val {
    let wrap = |v: VisitExpr| -> VisitExpr {
        let needs_exprs = v.needs_scope();
        let used_visits: Vec<(usize, VisitExpr)> = visit_binds
            .into_iter()
            .filter(|(tag, _)| v.uses_tag(*tag))
            .collect();
        if !needs_exprs && used_visits.len() == 1 {
            if let VisitExpr::LocalId(tag) = v {
                if tag == used_visits[0].0 {
                    return used_visits.into_iter().next().unwrap().1;
                }
            }
        }
        if !needs_exprs && used_visits.is_empty() {
            return v;
        }
        let mut binds = Vec::new();
        if needs_exprs {
            binds.extend(expr_binds);
        }
        for (tag, value) in used_visits {
            binds.push(Bind::Visit { tag, value });
        }
        VisitExpr::Let {
            binds,
            is_fn,
            body: Box::new(v),
        }
    };
    match result {
        Val::Entry(v) => Val::Entry(wrap(v)),
        Val::Key(v) => Val::Key(wrap(v)),
        other => other,
    }
}
