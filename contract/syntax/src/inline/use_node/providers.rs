use super::*;

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(in crate::inline) struct Provided {
    pub(in crate::inline) name: String,
    pub(in crate::inline) value: Expr,
    pub(in crate::inline) origin: Origin,
    request: Option<status::Request>,
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::inline) enum Origin {
    View,
    Slot(usize),
    Fallback,
}

impl Provided {
    /// Lets the components on a visit ask whether it is on screen.
    pub(in crate::inline) fn visit_visible(visit: &super::RouteVisit, span: crate::Span) -> Self {
        Self {
            name: visit_visible::VISIT_VISIBLE_INPUT.into(),
            value: visit_visible::provided(visit, span),
            origin: Origin::View,
            request: None,
        }
    }

    pub(super) fn new(b: &Binding, subst: &mut Subst<'_, Expr>, origin: Origin) -> Self {
        Self {
            name: b.name.clone(),
            value: subst_expr(&b.expr, subst),
            origin,
            request: status::request(subst, &b.expr),
        }
    }
}

/// Providers bypass view placement. Share repeated reads before substitution, including the reads
/// that the component's derives make. An expression past the placement budgets, such as a large
/// static table, stays as written. So does one that names an action: its reader needs the call.
pub(super) fn place(
    bindings: &[Binding],
    origin: Origin,
    c: &Component,
    derives: &[(&Binding, Expr)],
    subst: &mut Subst<'_, Expr>,
    shared: &BTreeSet<String>,
    ctx: &Ctx<'_>,
) -> Vec<Provided> {
    let inputs = std::cell::OnceCell::new();
    let place = |b: &Binding| {
        if !computed(&b.expr) || names_action(&b.expr, c, &ctx.file.shapes) {
            return Provided::new(b, subst, origin);
        }
        let inputs = inputs.get_or_init(|| Inputs::new(c, derives, subst.map(), shared, ctx));
        let Some(expr) = inputs.place(&b.expr, c, ctx) else {
            return Provided::new(b, subst, origin);
        };
        Provided {
            name: b.name.clone(),
            value: subst_expr(&expr, subst),
            origin,
            request: status::request(subst, &b.expr),
        }
    };
    bindings.iter().map(place).collect()
}

fn names_action(e: &Expr, c: &Component, shapes: &[crate::ast::ShapeDecl]) -> bool {
    let inputs = c.props.iter().chain(&c.injects);
    let takes_action = |ty| crate::inline::is_callback(ty, shapes);
    let inputs = inputs.filter(|p| p.ty.as_ref().is_some_and(takes_action));
    let names: BTreeSet<_> = (inputs.map(|p| &p.name))
        .chain(c.actions.iter().map(|a| &a.name))
        .collect();
    !names.is_empty()
        && e.walk().any(
            |e| matches!(e, Expr::Ident(name, _) | Expr::Call(name, ..) if names.contains(name)),
        )
}

/// What the provided values of one use can share.
struct Inputs<'s> {
    /// The computed props and injects.
    shared: &'s BTreeSet<String>,
    /// Those and the computed derives.
    names: BTreeSet<String>,
    /// The derives that read one of `shared`, each resolved in the component's own scope.
    readers: BTreeMap<String, Expr>,
}

impl<'s> Inputs<'s> {
    fn new(
        c: &Component,
        derives: &[(&Binding, Expr)],
        values: &BTreeMap<String, Expr>,
        shared: &'s BTreeSet<String>,
        ctx: &Ctx<'_>,
    ) -> Self {
        let mut names = shared.clone();
        for d in &c.derives {
            let value = values.get(&d.name);
            if value.is_some_and(|e| computed(e) && shared_reads::shareable(e, ctx)) {
                names.insert(d.name.clone());
            }
        }
        let refs = shared.iter().map(String::as_str).collect();
        let readers = derives
            .iter()
            .filter(|(_, e)| expr_mentions_free(e, &refs))
            .map(|(d, e)| (d.name.clone(), e.clone()))
            .collect();
        Self {
            shared,
            names,
            readers,
        }
    }

    /// `e` with a `let` for each input that it always reads twice, or `None` past the budgets.
    fn place(&self, e: &Expr, c: &Component, ctx: &Ctx<'_>) -> Option<Expr> {
        let share =
            |e: &Expr, names: &BTreeSet<String>| derives::share_props(e, names, &c.name).ok();
        let read: BTreeSet<_> = self.readers.keys().map(String::as_str).collect();
        if expr_mentions_free(e, &read) {
            // An alias of an input is that input. Another derive gets a `let` of its own, in
            // which its reads count with those of `e`.
            let own = |name: &&String| !matches!(self.readers.get(*name), Some(Expr::Ident(..)));
            let own = self.names.iter().filter(own).cloned().collect();
            let bound = share(e, &own)?;
            let mut readers = Subst::values(&self.readers, ctx.records);
            let whole = share(&subst_expr(&bound, &mut readers), self.shared);
            let binds =
                |e: &Expr| matches!(e, Expr::Let { name, .. } if self.shared.contains(name));
            // The derives written out can exceed the budgets. Then only the reads of `e` itself share.
            if let Some(whole) = whole.filter(|whole| whole.walk().any(binds)) {
                return Some(whole);
            }
        }
        share(e, &self.names)
    }
}

pub(in crate::inline) fn root_providers(
    ctx: &mut Ctx<'_>,
    subst: &mut Subst<'_, Expr>,
    app_root: bool,
) {
    for b in &ctx.file.components[0].provides {
        let origin = if app_root && ctx.file.is_preview_fallback(b) {
            Origin::Fallback
        } else {
            Origin::View
        };
        ctx.provides.push(Provided::new(b, subst, origin));
    }
}

/// Inline uses substitute these values. Shared uses pass them as arguments.
pub(in crate::inline) fn bind_injects<'a>(
    c: &'a Component,
    span: crate::Span,
    ctx: &mut Ctx<'a>,
    typed: bool,
    mut inputs: Option<&mut status::Inputs>,
    mut bind: impl FnMut(String, Expr),
) {
    let mut missing = Vec::new();
    let absent_stores = refusals::refuse_stores(c, span, ctx);
    for (index, p) in c.injects.iter().enumerate() {
        if let Some(value) = status::read(p, c, inputs.as_deref(), span, ctx) {
            bind(p.name.clone(), value);
            continue;
        }
        let action = p.ty.as_ref().is_some_and(is_action);
        let provided = ctx
            .provides
            .iter()
            .rev()
            .find(|b| b.name == p.name && (action || b.origin != Origin::Fallback));
        if let (Some(inputs), Some(source)) = (
            inputs.as_deref_mut(),
            provided.and_then(|b| b.request.as_ref()),
        ) {
            inputs.insert(p.name.clone(), source.clone());
        }
        let supplied = provided.map(|b| b.value.clone());
        let value = input_value(ctx, c, p, supplied, typed).unwrap_or_else(|| {
            if !refusals::of_stores(c, &absent_stores, &p.name) {
                missing.push(index);
            }
            absent(span)
        });
        bind(p.name.clone(), value);
    }
    if !missing.is_empty() {
        refuse_missing_injects(c, span, ctx, missing);
    }
}
